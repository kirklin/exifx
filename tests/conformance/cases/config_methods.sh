# Methods of ExifTool that programs in configuration files can call.

### config-set-new-values
cat > a.config <<'END'
# Each tag returns the results of some calls. (They must not call each other in the objects they create.)
sub main::show { return join '|', map { defined $_ ? $_ : 'undef' } @_ }
sub main::values_of { my $info = shift; return map { "$_=$$info{$_}" } sort keys %$info }

%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Composite' => {
        Set => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my $et = Image::ExifTool->new;
                my @r = ($et->SetNewValue('XMP:Title' => 'x'), $et->SetNewValue(NoSuchTag => 1));
                push @r, scalar($et->SetNewValue('IPTC:Keywords' => ['a', 'b'])), $et->GetNewValue('Keywords');
                push @r, $et->SetNewValue(Orientation => 3, Type => 'ValueConv', Group => 'IFD0');
                push @r, scalar($et->GetNewValue('Orientation')), $et->CountNewValues();
                $et->SetNewValue('IPTC:Keywords' => 'c', AddValue => 1, Replace => 0);
                push @r, join('+', $et->GetNewValue('IPTC:Keywords'));
                $et->SetNewValue();
                return main::show(@r, $et->CountNewValues());
            },
        },
        SaveAndRestore => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my $et = Image::ExifTool->new;
                $et->SetNewValue('XMP:Title' => 'x');
                my @r = ($et->SaveNewValues(), $et->SetNewValue('*'), $et->SetNewValue(Artist => 'y'));
                push @r, $et->CountNewValues();
                $et->RestoreNewValues();
                push @r, $et->CountNewValues(), $et->GetNewValue('Title');
                return main::show(@r);
            },
        },
        FromFile => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my $et = Image::ExifTool->new;
                my $jpg = "\xff\xd8\xff\xfe\0\x05abc\xff\xd9";
                my @r = main::values_of($et->SetNewValuesFromFile(\$jpg, 'Comment', 'XMP:Title<$Comment!'));
                push @r, main::values_of($et->SetNewValuesFromFile('none.jpg'));
                push @r, main::values_of($et->SetNewValuesFromFile($self, 'XMP:Title<Make', '-Artist', {Replace=>0}, 'Comment=x'));
                my $src = Image::ExifTool->new;
                $src->ImageInfo(\$jpg);
                push @r, main::values_of($et->SetNewValuesFromFile($src, 'Comment'));
                return main::show(@r, $et->CountNewValues());
            },
        },
        Groups => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my $et = Image::ExifTool->new;
                my @r = join('/', $et->GetNewGroups());
                $et->SetNewGroups('XMP', 'EXIF');
                push @r, join('/', $et->GetNewGroups());
                $et->SetNewGroups();
                return main::show(@r, join('/', $et->GetNewGroups()));
            },
        },
        InMemory => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my $et = Image::ExifTool->new;
                my ($jpg, $out) = ("\xff\xd8\xff\xd9");
                $et->SetNewValue('XMP:Title' => 'x');
                my @r = ($et->WriteInfo(\$jpg, \$out), length $out, $et->WriteInfo(\$jpg), length $jpg);
                push @r, main::values_of(Image::ExifTool::ImageInfo(\$jpg, 'Title', 'Comment'));
                push @r, main::values_of($self->GetInfo('FileType', 'MIMEType'));
                $et->SetNewValue();
                push @r, $et->WriteInfo(\$jpg), $et->GetValue('Error');
                undef $out;
                push @r, $et->WriteInfo(undef, \$out, 'XMP'), $et->GetValue('Error');
                $et->SetNewValue('XMP:Title' => 'x');
                push @r, $et->WriteInfo(undef, \$out, 'XMP'), length $out;
                return main::show(@r, $et->WriteInfo('none.jpg', 'x.jpg'), $et->GetValue('Error'));
            },
        },
        Files => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my $et = Image::ExifTool->new;
                $et->SetNewValue(Artist => 'x');
                my @r = ($et->WriteInfo('a.jpg', 'b.jpg'), $et->WriteInfo('a.jpg', 'b.jpg'), $et->GetValue('Error'));
                $et->SetNewValue(Copyright => 'y');
                push @r, $et->WriteInfo('b.jpg'), $et->WriteInfo('b.jpg', undef), $et->WriteInfo(undef, 'c.xmp');
                push @r, $et->SetFileName('c.xmp', 'd.xmp'), -e 'd.xmp' ? 1 : 0;
                return main::show(@r);
            },
        },
        Text => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my %values;
                my @r = map { $self->InsertTagValues('$make $none b', undef, $_) } 'Silent', undef, \%values;
                push @r, main::values_of(\%values), $self->InsertTagValues('$filetype: $$ $/x', ['FileType'], 'Error');
                return main::show(@r);
            },
        },
        Lists => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my @r = map { Image::ExifTool::IsWritable($_) } 'Artist', 'XMP:all', 'ExifToolVersion', 'NoSuchTag';
                my @a = Image::ExifTool::GetAllTags('XMP-dc');
                push @r, "@a[0 .. 5]";
                @a = Image::ExifTool::GetWritableTags('IFD0');
                push @r, "@a[0 .. 5]";
                push @r, join(' ', Image::ExifTool::GetAllGroups(0)), join(' ', Image::ExifTool::GetDeleteGroups());
                return main::show(@r);
            },
        },
        NewTags => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my @r = Image::ExifTool::AddUserDefinedTags('Image::ExifTool::XMP::dc',
                    myTag => 'MyOwn', other => { Name => 'Other1', Writable => 'integer' });
                my $et = Image::ExifTool->new;
                push @r, Image::ExifTool::IsWritable('MyOwn'), $et->SetNewValue('XMP-dc:MyOwn', 'abc');
                push @r, $et->SetNewValue(Other1 => 'xx'), $et->SetNewValue(Other1 => 5);
                push @r, eval { Image::ExifTool::AddUserDefinedTags('Image::ExifTool::NoSuch::Table', a => 'B') };
                my $out;
                push @r, $et->WriteInfo(undef, \$out, 'XMP');
                return main::show(@r, main::values_of(Image::ExifTool::ImageInfo(\$out, 'XMP:*')));
            },
        },
        Alternate => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my $et = Image::ExifTool->new;
                my @r = ($et->SetAlternateFile('File1', 'a.jpg'), $et->SetAlternateFile('Fil', 'a.jpg'));
                push @r, $et->SetAlternateFile('File1'), $et->SetAlternateFile('file2', 'a.jpg');
                return main::show(@r);
            },
        },
    },
);
1;
END
cp $IMAGES/Writer.jpg a.jpg
for t in Set SaveAndRestore FromFile Groups InMemory Files Text Lists NewTags Alternate; do
exiftool -config a.config -$t a.jpg; done
exiftool -a -G1 -s -Artist -Copyright b.jpg d.xmp

### config-options-for-copied-tags
# Options for the tags that follow replace earlier ones, even if they are false
cat > a.config <<'END'
sub main::values_of { my $info = shift; return map { "$_=$$info{$_}" } sort keys %$info }
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Composite' => {
        Options => {
            Require => 'FileName',
            RawConv => q{
                return undef if $main::busy;
                local $main::busy = 1;
                my $jpg = "\xff\xd8\xff\xfe\0\x05abc\xff\xd9";
                my @r;
                foreach my $opts ([{AddValue=>1},{AddValue=>0}], [{AddValue=>1},{AddValue=>undef}], [{AddValue=>1},{}],
                    [{DelValue=>1},{DelValue=>0}], [{Protected=>1},{Protected=>0}], [{EditOnly=>1},{EditOnly=>0}],
                    [{EditGroup=>1},{EditGroup=>0}], [{Type=>'ValueConv'},{Type=>undef}], [{Group=>'XMP'},{Group=>undef}],
                    [{Replace=>0},{Replace=>undef}], [{ProtectSaved=>0},{ProtectSaved=>undef}], [{Shift=>0},{Shift=>undef}])
                {
                    my $et = Image::ExifTool->new;
                    $et->SetNewValuesFromFile(\$jpg, 'XMP:Subject<Comment');
                    my @i = main::values_of($et->SetNewValuesFromFile(\$jpg, $$opts[0], 'XMP:Subject<${Comment}1', $$opts[1],
                        'XMP:Subject<${Comment}2', 'XMP:Title<Comment', 'ThumbnailOffset<${Comment;$_=5}', 'Comment', 'Orientation<${Comment;$_=3}'));
                    my @v = $et->GetNewValue('XMP:Subject');
                    push @r, join(',', map({ "$_=" . ($$opts[1]{$_} // 'undef') } keys %{$$opts[1]}), @i, 'Subject:', @v, scalar($et->CountNewValues()));
                }
                return join "\n", @r;
            },
        },
    },
);
1;
END
exiftool -config a.config -b -Options $IMAGES/Writer.jpg
