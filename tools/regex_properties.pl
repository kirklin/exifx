#!/usr/bin/perl
# regex_properties.pl: make the table of Unicode properties for crates/exifx/src/perl/regex/property.rs
#
#   regex_properties.pl > TABLE
#
# Each row has the names of a property (without _ and in lower case) and the characters from
# 0 to 255 that have it, as four numbers of 64 bits, with a second set for /i if it differs.
use strict;
use warnings;
no warnings;    # (some properties are deprecated)

my @names = (
    # general categories
    qw(L Lu Ll Lt Lm Lo LC L& M Mn Mc Me N Nd Nl No P Pc Pd Ps Pe Pi Pf Po S Sm Sc Sk So Z Zs Zl Zp C Cc Cf Cs Co Cn),
    qw(Letter UppercaseLetter LowercaseLetter TitlecaseLetter CasedLetter ModifierLetter OtherLetter),
    qw(Mark NonspacingMark SpacingMark EnclosingMark Number DecimalNumber LetterNumber OtherNumber),
    qw(Punctuation Punct ConnectorPunctuation DashPunctuation OpenPunctuation ClosePunctuation),
    qw(InitialPunctuation FinalPunctuation OtherPunctuation Symbol MathSymbol CurrencySymbol ModifierSymbol),
    qw(OtherSymbol Separator SpaceSeparator LineSeparator ParagraphSeparator Other Control Format Surrogate),
    qw(PrivateUse Unassigned),
    # classes
    qw(Any All Assigned ASCII Latin1 Alphabetic Alpha Alnum Digit Upper Uppercase Lower Lowercase Title Titlecase),
    qw(Cased CaseIgnorable Space SpacePerl XPerlSpace WhiteSpace HorizSpace VertSpace Blank Cntrl Graph Print),
    qw(Word W XDigit HexDigit Hex AHex ASCIIHexDigit Dash Hyphen Math Quote QuotationMark Diacritic Extender),
    qw(PosixAlpha PosixAlnum PosixBlank PosixCntrl PosixDigit PosixGraph PosixLower PosixPrint PosixPunct),
    qw(PosixSpace PosixUpper PosixWord PosixXDigit PerlSpace PerlWord),
    qw(XPosixAlpha XPosixAlnum XPosixBlank XPosixCntrl XPosixDigit XPosixGraph XPosixLower XPosixPrint),
    qw(XPosixPunct XPosixSpace XPosixUpper XPosixWord XPosixXDigit),
    qw(IDStart IDContinue IDS IDC XIDStart XIDContinue XIDS XIDC PatternSyntax PatternWhiteSpace GraphemeBase),
    qw(GraphemeExtend DefaultIgnorableCodePoint Terminal TerminalPunctuation STerm SentenceTerminal),
    qw(Ideographic SoftDotted ChangesWhenUppercased ChangesWhenLowercased Emoji),
    # scripts and blocks
    qw(Latin Latn Common Zyyy Greek Cyrillic Han Hiragana Katakana Arabic Hebrew Thai Hangul Devanagari),
    qw(Armenian Georgian Inherited Unknown BasicLatin InBasicLatin InLatin1 InLatin1Supplement),
    qw(Latin1Supplement InLatinExtendedA InGreek InCyrillic),
);

# the characters that match, as numbers
sub words {
    my $re = shift;
    my @words;
    foreach my $first (0, 64, 128, 192) {
        my $bits = '';
        foreach ($first .. $first + 63) {
            my $char = chr;
            utf8::upgrade($char);
            $bits = ($char =~ $re ? 1 : 0) . $bits;
        }
        push @words, sprintf '0x%x', oct "0b$bits";
    }
    return join ', ', @words;
}

my (%seen, %rows);
foreach my $name (@names) {
    my $key = lc $name;
    next if $seen{$key}++;
    my ($re, $fold) = (eval { qr/^\p{$name}\z/ }, eval { qr/^\p{$name}\z/i });
    unless ($re) {
        warn "No property $name\n";
        next;
    }
    my ($plain, $both) = (words($re), words($fold));
    my $row = "[$plain], " . ($plain eq $both ? 'None' : "Some([$both])");
    push @{$rows{$row}}, $key;
}
foreach my $row (sort { $rows{$a}[0] cmp $rows{$b}[0] } keys %rows) {
    print '    ("', join(' ', sort @{$rows{$row}}), "\", $row),\n";
}
