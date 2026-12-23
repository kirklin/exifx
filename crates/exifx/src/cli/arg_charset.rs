// SPDX-License-Identifier: GPL-3.0-or-later
//! The character set of the arguments on Windows.
//!
//! Perl gets the arguments in the character set of the system there, and scripts tell ExifTool its name:
//! `exiftool -L -artist=Müller a.jpg`. Here, the arguments are Unicode. For the same effect, they are changed to
//! the character set that the script gives.

use crate::engine::charset::{charset_name, decompose, recompose, TextOrder};
use crate::value::Str;
use std::collections::VecDeque;

/// Change the arguments of a script to the character set that it has chosen with `-L` or `-charset`.
pub fn recode(args: &mut VecDeque<Str>) {
    let Some(charset) = chosen_charset(args) else { return };
    for arg in args.iter_mut().filter(|a| !a.is_ascii()) {
        let chars = decompose(None, arg, "UTF8", TextOrder::Current);
        *arg = recompose(None, &chars, Some(&charset.to_text()), TextOrder::Current);
    }
}

/// The character set for values, or the one for file names. They are the same unless one of them isn't given. `None`
/// stands for UTF-8.
fn chosen_charset(args: &VecDeque<Str>) -> Option<Str> {
    let (mut for_values, mut for_names) = (None, None);
    for (i, arg) in args.iter().enumerate() {
        if *arg == "-L" {
            for_values = charset_name(b"Latin");
        } else if let (true, Some(value)) = (arg.eq_ignore_ascii_case(b"-charset"), args.get(i + 1)) {
            let mut parts = value.splitn(2, |b| *b == b'=');
            match (parts.next().unwrap_or_default(), parts.next()) {
                (charset, None) => for_values = charset_name(charset),
                (kind, Some(charset)) if kind.eq_ignore_ascii_case(b"exiftool") => for_values = charset_name(charset),
                (kind, Some(charset)) if kind.eq_ignore_ascii_case(b"filename") => for_names = charset_name(charset),
                _ => {}
            }
        }
    }
    let is_other = |c: &&str| *c != "UTF8";
    for_values.filter(is_other).or(for_names.filter(is_other)).map(Str::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recoded(args: &str) -> Vec<Vec<u8>> {
        let mut args: VecDeque<Str> = args.split(' ').map(Str::from).collect();
        recode(&mut args);
        args.into_iter().filter(|a| !a.is_ascii()).map(Str::into_vec).collect()
    }

    #[test]
    fn arguments() {
        let utf8 = vec!["é.jpg".as_bytes().to_vec()];
        let latin = vec![b"\xe9.jpg".to_vec()];
        for args in ["é.jpg", "-charset utf8 é.jpg", "-charset iptc=latin é.jpg", "-charset filename= é.jpg", "-l é.jpg"] {
            assert_eq!(recoded(args), utf8, "{args}");
        }
        for args in ["é.jpg -L", "-charset latin é.jpg", "-Charset ExifTool=cp1252 é.jpg", "-charset FileName=Latin1 é.jpg"] {
            assert_eq!(recoded(args), latin, "{args}");
        }
        assert_eq!(recoded("-charset filename=utf8 -L é.jpg"), latin);
        assert_eq!(recoded("-charset filename=latin -charset cp1251 -title=Жé"), [b"-title=\xc6?"]);
    }
}
