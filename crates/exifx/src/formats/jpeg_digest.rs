// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `JPEGDigest.pm`: identify the software or camera that wrote a JPEG image, and
//! its quality setting, from the quantization tables.

use crate::engine::binary::get8u;
use crate::engine::table::table;
use crate::engine::tag::Conv;
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::PStr;
use md5::{Digest, Md5};

/// Limits for the sum of some values from the first two tables, and for the sum of all
/// values, for each quality from 1 to 100.
struct Limits {
    hash: [i64; 100],
    sums: [i64; 100],
}

const COLOR: Limits = Limits {
    #[rustfmt::skip]
    hash: [
        1020, 1015,  932,  848,  780,  735,  702,  679,  660,  645,
         632,  623,  613,  607,  600,  594,  589,  585,  581,  571,
         555,  542,  529,  514,  494,  474,  457,  439,  424,  410,
         397,  386,  373,  364,  351,  341,  334,  324,  317,  309,
         299,  294,  287,  279,  274,  267,  262,  257,  251,  247,
         243,  237,  232,  227,  222,  217,  213,  207,  202,  198,
         192,  188,  183,  177,  173,  168,  163,  157,  153,  148,
         143,  139,  132,  128,  125,  119,  115,  108,  104,   99,
          94,   90,   84,   79,   74,   70,   64,   59,   55,   49,
          45,   40,   34,   30,   25,   20,   15,   11,    6,    4,
    ],
    #[rustfmt::skip]
    sums: [
        32640, 32635, 32266, 31495, 30665, 29804, 29146, 28599, 28104, 27670,
        27225, 26725, 26210, 25716, 25240, 24789, 24373, 23946, 23572, 22846,
        21801, 20842, 19949, 19121, 18386, 17651, 16998, 16349, 15800, 15247,
        14783, 14321, 13859, 13535, 13081, 12702, 12423, 12056, 11779, 11513,
        11135, 10955, 10676, 10392, 10208,  9928,  9747,  9564,  9369,  9193,
         9017,  8822,  8639,  8458,  8270,  8084,  7896,  7710,  7527,  7347,
         7156,  6977,  6788,  6607,  6422,  6236,  6054,  5867,  5684,  5495,
         5305,  5128,  4945,  4751,  4638,  4442,  4248,  4065,  3888,  3698,
         3509,  3326,  3139,  2957,  2775,  2586,  2405,  2216,  2037,  1846,
         1666,  1483,  1297,  1109,   927,   735,   554,   375,   201,   128,
    ],
};

const GRAY: Limits = Limits {
    #[rustfmt::skip]
    hash: [
        510,  505,  422,  380,  355,  338,  326,  318,  311,  305,
        300,  297,  293,  291,  288,  286,  284,  283,  281,  280,
        279,  278,  277,  273,  262,  251,  243,  233,  225,  218,
        211,  205,  198,  193,  186,  181,  177,  172,  168,  164,
        158,  156,  152,  148,  145,  142,  139,  136,  133,  131,
        129,  126,  123,  120,  118,  115,  113,  110,  107,  105,
        102,  100,   97,   94,   92,   89,   87,   83,   81,   79,
         76,   74,   70,   68,   66,   63,   61,   57,   55,   52,
         50,   48,   44,   42,   39,   37,   34,   31,   29,   26,
         24,   21,   18,   16,   13,   11,    8,    6,    3,    2,
    ],
    #[rustfmt::skip]
    sums: [
        16320, 16315, 15946, 15277, 14655, 14073, 13623, 13230, 12859, 12560,
        12240, 11861, 11456, 11081, 10714, 10360, 10027,  9679,  9368,  9056,
         8680,  8331,  7995,  7668,  7376,  7084,  6823,  6562,  6345,  6125,
         5939,  5756,  5571,  5421,  5240,  5086,  4976,  4829,  4719,  4616,
         4463,  4393,  4280,  4166,  4092,  3980,  3909,  3835,  3755,  3688,
         3621,  3541,  3467,  3396,  3323,  3247,  3170,  3096,  3021,  2952,
         2874,  2804,  2727,  2657,  2583,  2509,  2437,  2362,  2290,  2211,
         2136,  2068,  1996,  1915,  1858,  1773,  1692,  1620,  1552,  1477,
         1398,  1326,  1251,  1179,  1109,  1031,   961,   884,   814,   736,
          667,   592,   518,   441,   369,   292,   221,   151,    86,    64,
    ],
};

/// Estimate the JPEG quality from the DQT segments (this is the method of ImageMagick).
/// Returns `None` if it is unknown.
///
/// @perl Image::ExifTool::JPEGDigest::EstimateQuality
pub fn estimate_quality(dqt: &[Option<PStr>]) -> Option<i64> {
    // unpack DQT segments and sum quantization tables
    let tables: Vec<&[u8]> = dqt
        .iter()
        .flatten()
        .flat_map(|d| d.chunks(65).filter_map(|t| t.get(1..65)))
        .take(4)
        .collect();
    let first = tables.first()?;
    let sum: i64 = tables.iter().flat_map(|t| t.iter()).map(|&b| i64::from(b)).sum();
    let mut hash = get8u(first, 2) + get8u(first, 53);
    let limits = match tables.get(1) {
        Some(t) => {
            hash += get8u(t, 0) + get8u(t, 63);
            &COLOR
        }
        None => &GRAY,
    };
    let (i, (h, s)) = limits.hash.iter().zip(limits.sums).enumerate().find(|(_, (h, s))| hash >= **h || sum >= *s)?;
    ((hash <= *h && sum <= s) || i >= 50).then_some(i as i64 + 1)
}

/// Calculate JPEGDigest and/or JPEGQualityEstimate from the DQT segments and the
/// sampling factors of the components.
///
/// @perl Image::ExifTool::JPEGDigest::Calculate
pub fn calculate(et: &mut ExifTool, dqt: &[Option<PStr>], sub_sampling: Option<&str>) {
    // estimate JPEG quality if requested
    let all = et.options.request_all.to_int() > 2;
    if all || et.is_requested("jpegqualityestimate") {
        let quality = estimate_quality(dqt).map_or_else(|| "<unknown>".to_string(), |q| q.to_string());
        et.found_tag("JPEGQualityEstimate", quality);
    }
    let Some(sub_sampling) = sub_sampling.filter(|_| all || et.is_requested("jpegdigest")) else { return };
    // create a string of DQT tables (in indexed order), separated by zero bytes
    let tables: Vec<&[u8]> = dqt.iter().flatten().map(|d| &d[..]).filter(|d| !d.is_empty()).collect();
    let mut digest: String = Md5::digest(tables.join(&0)).iter().map(|b| format!("{b:02x}")).collect();
    // add sub-sampling string unless we get a match without it
    let known = pdata!("JPEGDigest.pm/PrintConv");
    if !known.contains(&digest) {
        digest = format!("{digest}:{sub_sampling}");
    }
    // add print conversion for JPEGDigest dynamically so it doesn't
    // bulk up the documentation and slow down loading unnecessarily
    if let Some(info) = table("Extra").info("JPEGDigest").filter(|t| t.print_conv().is_none()) {
        info.set_print_conv(Conv::from_sv(&known.to_sv()));
    }
    et.found_tag("JPEGDigest", digest);
}

crate::subs! { "Image::ExifTool::JPEGDigest" =>
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Table with the same value everywhere.
    fn dqt(tables: &[u8]) -> Option<PStr> {
        Some(tables.iter().enumerate().flat_map(|(i, v)| [vec![i as u8], vec![*v; 64]].concat()).collect::<Vec<_>>().into())
    }

    // (expected values are from ExifTool)
    #[test]
    fn quality() {
        assert_eq!(estimate_quality(&[None, None]), None);
        assert_eq!(estimate_quality(&[Some(PStr::from(b"\0\x01\x02"))]), None);
        assert_eq!(estimate_quality(&[dqt(&[1]), dqt(&[1])]), Some(100));
        assert_eq!(estimate_quality(&[dqt(&[1, 1])]), Some(100));
        assert_eq!(estimate_quality(&[dqt(&[10])]), Some(92));
        assert_eq!(estimate_quality(&[dqt(&[100])]), None);
        assert_eq!(estimate_quality(&[dqt(&[255, 255])]), Some(1));
    }
}
