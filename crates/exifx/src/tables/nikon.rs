// SPDX-License-Identifier: GPL-3.0-or-later
//! Nikon EXIF maker notes tags.

use super::{exif, icc_profile, iptc, nikon_capture, nikon_custom, nikon_settings, print_date, print_im, xmp, Cx};
use super::def::{choice, id, info, key, tag, text_id, Conv, Data, Lookup, Names, Namespace, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::formats::exif::{convert_fraction, exif_date, print_exposure_time, print_f_number, print_fraction};
use crate::formats::exif::lens::print_lens_info;
use crate::formats::gps::{convert_time_stamp, print_time_stamp, to_degrees, to_dms, DmsFormat};
use crate::formats::icc_profile::validate_icc;
use crate::formats::nikon::{
    format_string, lens_id_conv, print_pc, print_pc_inv, process_nikon, process_nikon_avi,
    process_nikon_capture_offsets, process_nikon_mov, write_nikon,
};
use crate::formats::nikon::af::{
    af_point_left_right, af_point_name, af_point_number, af_point_up_down, print_af_points, print_af_points_grid,
    print_af_points_grid_inv, print_af_points_inv,
};
use crate::formats::nikon::encrypted::{process_nikon_encrypted, write_nikon_encrypted};
use crate::formats::nikon_capture::process_edit_versions;
use crate::formats::xmp::{base64_data, process_xmp};
use crate::value::*;
use crate::write::exif::{check_exif, convert_lens_info, write_exif};

/// AF point indices for models with 51 focus points, eg. D3 A1 A2 A3 A4 A5 A6 A7 A8 A9 B1 B2 B3 B4 B5 B6 B7 B8 B9 B10
/// B11 C1 C2 C3 C4 C5 C6 C7 C8 C9 C10 C11 D1 D2 D3 D4 D5 D6 D7 D8 D9 D10 D11 E1 E2 E3 E4 E5 E6 E7 E8 E9.
pub static AF_POINTS51: &[&str] = &[
    "C6", "B6", "A5", "D6", "E5", "C7", "B7", "A6", "D7", "E6", "C5", "B5", "A4", "D5", "E4", "C8",
    "B8", "A7", "D8", "E7", "C9", "B9", "A8", "D9", "E8", "C10", "B10", "A9", "D10", "E9", "C11",
    "B11", "D11", "C4", "B4", "A3", "D4", "E3", "C3", "B3", "A2", "D3", "E2", "C2", "B2", "A1",
    "D2", "E1", "C1", "B1", "D1",
];

/// AF point indices for models with 39 focus points, eg. D7000 A1 A2 A3 B1 B2 B3 B4 B5 B6 B7 B8 B9 B10 B11 C1 C2 C3
/// C4 C5 C6 C7 C8 C9 C10 C11 D1 D2 D3 D4 D5 D6 D7 D8 D9 D10 D11 E1 E2 E3.
pub static AF_POINTS39: &[&str] = &[
    "C6", "B6", "A2", "D6", "E2", "C7", "B7", "A3", "D7", "E3", "C5", "B5", "A1", "D5", "E1", "C8",
    "B8", "D8", "C9", "B9", "D9", "C10", "B10", "D10", "C11", "B11", "D11", "C4", "B4", "D4", "C3",
    "B3", "D3", "C2", "B2", "D2", "C1", "B1", "D1",
];

/// AF point indices for models with 153 focus points, eg. D5,D500 - 9 rows (A-I) with 17 columns (1-17), center is E9
/// - 55 of these are selectable cross points (odd rows and columns 1,3,4,6,7,9,11,12,14,15,17)
pub static AF_POINTS153: &[&str] = &[
    "E9", "D9", "C9", "B9", "A9", "F9", "G9", "H9", "I9", "E10", "D10", "C10", "B10", "A10", "F10",
    "G10", "H10", "I10", "E11", "D11", "C11", "B11", "A11", "F11", "G11", "H11", "I11", "E8", "D8",
    "C8", "B8", "A8", "F8", "G8", "H8", "I8", "E7", "D7", "C7", "B7", "A7", "F7", "G7", "H7", "I7",
    "E12", "D12", "C12", "B12", "A12", "F12", "G12", "H12", "I12", "E13", "D13", "C13", "B13",
    "A13", "F13", "G13", "H13", "I13", "E14", "D14", "C14", "B14", "A14", "F14", "G14", "H14",
    "I14", "E15", "D15", "C15", "B15", "A15", "F15", "G15", "H15", "I15", "E16", "D16", "C16",
    "B16", "A16", "F16", "G16", "H16", "I16", "E17", "D17", "C17", "B17", "A17", "F17", "G17",
    "H17", "I17", "E6", "D6", "C6", "B6", "A6", "F6", "G6", "H6", "I6", "E5", "D5", "C5", "B5",
    "A5", "F5", "G5", "H5", "I5", "E4", "D4", "C4", "B4", "A4", "F4", "G4", "H4", "I4", "E3", "D3",
    "C3", "B3", "A3", "F3", "G3", "H3", "I3", "E2", "D2", "C2", "B2", "A2", "F2", "G2", "H2", "I2",
    "E1", "D1", "C1", "B1", "A1", "F1", "G1", "H1", "I1",
];

/// AF point indices for models with 135 focus points, eg. 1J1 - 9 rows (A-I) with 15 columns (1-15), center is E8 -
/// odd columns, columns 2 and 14, and the remaining corner points are not used in 41-point mode.
pub static AF_POINTS135: &[&str] = &[
    "E8", "D8", "C8", "B8", "A8", "F8", "G8", "H8", "I8", "E9", "D9", "C9", "B9", "A9", "F9", "G9",
    "H9", "I9", "E7", "D7", "C7", "B7", "A7", "F7", "G7", "H7", "I7", "E10", "D10", "C10", "B10",
    "A10", "F10", "G10", "H10", "I10", "E11", "D11", "C11", "B11", "A11", "F11", "G11", "H11",
    "I11", "E12", "D12", "C12", "B12", "A12", "F12", "G12", "H12", "I12", "E13", "D13", "C13",
    "B13", "A13", "F13", "G13", "H13", "I13", "E14", "D14", "C14", "B14", "A14", "F14", "G14",
    "H14", "I14", "E15", "D15", "C15", "B15", "A15", "F15", "G15", "H15", "I15", "E6", "D6", "C6",
    "B6", "A6", "F6", "G6", "H6", "I6", "E5", "D5", "C5", "B5", "A5", "F5", "G5", "H5", "I5", "E4",
    "D4", "C4", "B4", "A4", "F4", "G4", "H4", "I4", "E3", "D3", "C3", "B3", "A3", "F3", "G3", "H3",
    "I3", "E2", "D2", "C2", "B2", "A2", "F2", "G2", "H2", "I2", "E1", "D1", "C1", "B1", "A1", "F1",
    "G1", "H1", "I1",
];

pub static AF_POINTS81: &[&str] = &[
    "E5", "D5", "C5", "B5", "A5", "F5", "G5", "H5", "I5", "E6", "D6", "C6", "B6", "A6", "F6", "G6",
    "H6", "I6", "E4", "D4", "C4", "B4", "A4", "F4", "G4", "H4", "I4", "E7", "D7", "C7", "B7", "A7",
    "F7", "G7", "H7", "I7", "E3", "D3", "C3", "B3", "A3", "F3", "G3", "H3", "I3", "E8", "D8", "C8",
    "B8", "A8", "F8", "G8", "H8", "I8", "E2", "D2", "C2", "B2", "A2", "F2", "G2", "H2", "I2", "E9",
    "D9", "C9", "B9", "A9", "F9", "G9", "H9", "I9", "E1", "D1", "C1", "B1", "A1", "F1", "G1", "H1",
    "I1",
];

/// AF point indices for models with 105 focus points, eg. D6 - 7 rows (A-G) with 15 columns (1-15), center is D8.
pub static AF_POINTS105: &[&str] = &[
    "D8", "C8", "B8", "A8", "E8", "F8", "G8", "D9", "C9", "B9", "A9", "E9", "F9", "G9", "D10",
    "C10", "B10", "A10", "E10", "F10", "G10", "D7", "C7", "B7", "A7", "E7", "F7", "G7", "D6", "C6",
    "B6", "A6", "E6", "F6", "G6", "D11", "C11", "B11", "A11", "E11", "F11", "G11", "D12", "C12",
    "B12", "A12", "E12", "F12", "G12", "D13", "C13", "B13", "A13", "E13", "F13", "G13", "D14",
    "C14", "B14", "A14", "E14", "F14", "G14", "D15", "C15", "B15", "A15", "E15", "F15", "G15", "D5",
    "C5", "B5", "A5", "E5", "F5", "G5", "D4", "C4", "B4", "A4", "E4", "F4", "G4", "D3", "C3", "B3",
    "A3", "E3", "F3", "G3", "D2", "C2", "B2", "A2", "E2", "F2", "G2", "D1", "C1", "B1", "A1", "E1",
    "F1", "G1",
];

pub static AF_POINTS405: &[&str] = &[
    "A1", "A2", "A3", "A4", "A5", "A6", "A7", "A8", "A9", "A10", "A11", "A12", "A13", "A14", "A15",
    "A16", "A17", "A18", "A19", "A20", "A21", "A22", "A23", "A24", "A25", "A26", "A27", "B1", "B2",
    "B3", "B4", "B5", "B6", "B7", "B8", "B9", "B10", "B11", "B12", "B13", "B14", "B15", "B16",
    "B17", "B18", "B19", "B20", "B21", "B22", "B23", "B24", "B25", "B26", "B27", "C1", "C2", "C3",
    "C4", "C5", "C6", "C7", "C8", "C9", "C10", "C11", "C12", "C13", "C14", "C15", "C16", "C17",
    "C18", "C19", "C20", "C21", "C22", "C23", "C24", "C25", "C26", "C27", "D1", "D2", "D3", "D4",
    "D5", "D6", "D7", "D8", "D9", "D10", "D11", "D12", "D13", "D14", "D15", "D16", "D17", "D18",
    "D19", "D20", "D21", "D22", "D23", "D24", "D25", "D26", "D27", "E1", "E2", "E3", "E4", "E5",
    "E6", "E7", "E8", "E9", "E10", "E11", "E12", "E13", "E14", "E15", "E16", "E17", "E18", "E19",
    "E20", "E21", "E22", "E23", "E24", "E25", "E26", "E27", "F1", "F2", "F3", "F4", "F5", "F6",
    "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20",
    "F21", "F22", "F23", "F24", "F25", "F26", "F27", "G1", "G2", "G3", "G4", "G5", "G6", "G7", "G8",
    "G9", "G10", "G11", "G12", "G13", "G14", "G15", "G16", "G17", "G18", "G19", "G20", "G21", "G22",
    "G23", "G24", "G25", "G26", "G27", "H1", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10",
    "H11", "H12", "H13", "H14", "H15", "H16", "H17", "H18", "H19", "H20", "H21", "H22", "H23",
    "H24", "H25", "H26", "H27", "I1", "I2", "I3", "I4", "I5", "I6", "I7", "I8", "I9", "I10", "I11",
    "I12", "I13", "I14", "I15", "I16", "I17", "I18", "I19", "I20", "I21", "I22", "I23", "I24",
    "I25", "I26", "I27", "J1", "J2", "J3", "J4", "J5", "J6", "J7", "J8", "J9", "J10", "J11", "J12",
    "J13", "J14", "J15", "J16", "J17", "J18", "J19", "J20", "J21", "J22", "J23", "J24", "J25",
    "J26", "J27", "K1", "K2", "K3", "K4", "K5", "K6", "K7", "K8", "K9", "K10", "K11", "K12", "K13",
    "K14", "K15", "K16", "K17", "K18", "K19", "K20", "K21", "K22", "K23", "K24", "K25", "K26",
    "K27", "L1", "L2", "L3", "L4", "L5", "L6", "L7", "L8", "L9", "L10", "L11", "L12", "L13", "L14",
    "L15", "L16", "L17", "L18", "L19", "L20", "L21", "L22", "L23", "L24", "L25", "L26", "L27", "M1",
    "M2", "M3", "M4", "M5", "M6", "M7", "M8", "M9", "M10", "M11", "M12", "M13", "M14", "M15", "M16",
    "M17", "M18", "M19", "M20", "M21", "M22", "M23", "M24", "M25", "M26", "M27", "N1", "N2", "N3",
    "N4", "N5", "N6", "N7", "N8", "N9", "N10", "N11", "N12", "N13", "N14", "N15", "N16", "N17",
    "N18", "N19", "N20", "N21", "N22", "N23", "N24", "N25", "N26", "N27", "O1", "O2", "O3", "O4",
    "O5", "O6", "O7", "O8", "O9", "O10", "O11", "O12", "O13", "O14", "O15", "O16", "O17", "O18",
    "O19", "O20", "O21", "O22", "O23", "O24", "O25", "O26", "O27",
];

pub static AF_POINTS299: &[&str] = &[
    "A1", "A2", "A3", "A4", "A5", "A6", "A7", "A8", "A9", "A10", "A11", "A12", "A13", "A14", "A15",
    "A16", "A17", "A18", "A19", "A20", "A21", "A22", "A23", "B1", "B2", "B3", "B4", "B5", "B6",
    "B7", "B8", "B9", "B10", "B11", "B12", "B13", "B14", "B15", "B16", "B17", "B18", "B19", "B20",
    "B21", "B22", "B23", "C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "C11", "C12",
    "C13", "C14", "C15", "C16", "C17", "C18", "C19", "C20", "C21", "C22", "C23", "D1", "D2", "D3",
    "D4", "D5", "D6", "D7", "D8", "D9", "D10", "D11", "D12", "D13", "D14", "D15", "D16", "D17",
    "D18", "D19", "D20", "D21", "D22", "D23", "E1", "E2", "E3", "E4", "E5", "E6", "E7", "E8", "E9",
    "E10", "E11", "E12", "E13", "E14", "E15", "E16", "E17", "E18", "E19", "E20", "E21", "E22",
    "E23", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14",
    "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "G1", "G2", "G3", "G4", "G5",
    "G6", "G7", "G8", "G9", "G10", "G11", "G12", "G13", "G14", "G15", "G16", "G17", "G18", "G19",
    "G20", "G21", "G22", "G23", "H1", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "H11",
    "H12", "H13", "H14", "H15", "H16", "H17", "H18", "H19", "H20", "H21", "H22", "H23", "I1", "I2",
    "I3", "I4", "I5", "I6", "I7", "I8", "I9", "I10", "I11", "I12", "I13", "I14", "I15", "I16",
    "I17", "I18", "I19", "I20", "I21", "I22", "I23", "J1", "J2", "J3", "J4", "J5", "J6", "J7", "J8",
    "J9", "J10", "J11", "J12", "J13", "J14", "J15", "J16", "J17", "J18", "J19", "J20", "J21", "J22",
    "J23", "K1", "K2", "K3", "K4", "K5", "K6", "K7", "K8", "K9", "K10", "K11", "K12", "K13", "K14",
    "K15", "K16", "K17", "K18", "K19", "K20", "K21", "K22", "K23", "L1", "L2", "L3", "L4", "L5",
    "L6", "L7", "L8", "L9", "L10", "L11", "L12", "L13", "L14", "L15", "L16", "L17", "L18", "L19",
    "L20", "L21", "L22", "L23", "M1", "M2", "M3", "M4", "M5", "M6", "M7", "M8", "M9", "M10", "M11",
    "M12", "M13", "M14", "M15", "M16", "M17", "M18", "M19", "M20", "M21", "M22", "M23",
];

/// AF point indices for 209/231 focus point(single-point AF) cameras equipped with Expeed 7 processor eg. Z50ii).
/// Single-point AF array is 11 rows x 19 columns. - Auto Area AF has 2 additional columns available and provides 231
/// focus points. Uses 11 rows (A-K) and 21 columns (1-21), center is F11.
pub static AF_POINTS231: &[&str] = &[
    "A1", "A2", "A3", "A4", "A5", "A6", "A7", "A8", "A9", "A10", "A11", "A12", "A13", "A14", "A15",
    "A16", "A17", "A18", "A19", "A20", "A21", "B1", "B2", "B3", "B4", "B5", "B6", "B7", "B8", "B9",
    "B10", "B11", "B12", "B13", "B14", "B15", "B16", "B17", "B18", "B19", "B20", "B21", "C1", "C2",
    "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "C11", "C12", "C13", "C14", "C15", "C16",
    "C17", "C18", "C19", "C20", "C21", "D1", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10",
    "D11", "D12", "D13", "D14", "D15", "D16", "D17", "D18", "D19", "D20", "D21", "E1", "E2", "E3",
    "E4", "E5", "E6", "E7", "E8", "E9", "E10", "E11", "E12", "E13", "E14", "E15", "E16", "E17",
    "E18", "E19", "E20", "E21", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11",
    "F12", "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20", "F21", "G1", "G2", "G3", "G4",
    "G5", "G6", "G7", "G8", "G9", "G10", "G11", "G12", "G13", "G14", "G15", "G16", "G17", "G18",
    "G19", "G20", "G21", "H1", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "H11", "H12",
    "H13", "H14", "H15", "H16", "H17", "H18", "H19", "H20", "H21", "I1", "I2", "I3", "I4", "I5",
    "I6", "I7", "I8", "I9", "I10", "I11", "I12", "I13", "I14", "I15", "I16", "I17", "I18", "I19",
    "I20", "I21", "J1", "J2", "J3", "J4", "J5", "J6", "J7", "J8", "J9", "J10", "J11", "J12", "J13",
    "J14", "J15", "J16", "J17", "J18", "J19", "J20", "J21", "K1", "K2", "K3", "K4", "K5", "K6",
    "K7", "K8", "K9", "K10", "K11", "K12", "K13", "K14", "K15", "K16", "K17", "K18", "K19", "K20",
    "K21",
];

/// Text encoding used in LocationInfo.
pub static NIKON_TEXT_ENCODING: Names = &[(0, "n/a"), (1, "UTF8"), (2, "UTF16")];

/// Decoding tables from.
pub static XLAT: &[&[i64]] = &[
    &[
        193, 191, 109, 13, 89, 197, 19, 157, 131, 97, 107, 79, 199, 127, 61, 61, 83, 89, 227, 199,
        233, 47, 149, 167, 149, 31, 223, 127, 43, 41, 199, 13, 223, 7, 239, 113, 137, 61, 19, 61,
        59, 19, 251, 13, 137, 193, 101, 31, 179, 13, 107, 41, 227, 251, 239, 163, 107, 71, 127, 149,
        53, 167, 71, 79, 199, 241, 89, 149, 53, 17, 41, 97, 241, 61, 179, 43, 13, 67, 137, 193, 157,
        157, 137, 101, 241, 233, 223, 191, 61, 127, 83, 151, 229, 233, 149, 23, 29, 61, 139, 251,
        199, 227, 103, 167, 7, 241, 113, 167, 83, 181, 41, 137, 229, 43, 167, 23, 41, 233, 79, 197,
        101, 109, 107, 239, 13, 137, 73, 47, 179, 67, 83, 101, 29, 73, 163, 19, 137, 89, 239, 107,
        239, 101, 29, 11, 89, 19, 227, 79, 157, 179, 41, 67, 43, 7, 29, 149, 89, 89, 71, 251, 229,
        233, 97, 71, 47, 53, 127, 23, 127, 239, 127, 149, 149, 113, 211, 163, 11, 113, 163, 173, 11,
        59, 181, 251, 163, 191, 79, 131, 29, 173, 233, 47, 113, 101, 163, 229, 7, 53, 61, 13, 181,
        233, 229, 71, 59, 157, 239, 53, 163, 191, 179, 223, 83, 211, 151, 83, 73, 113, 7, 53, 97,
        113, 47, 67, 47, 17, 223, 23, 151, 251, 149, 59, 127, 107, 211, 37, 191, 173, 199, 197, 197,
        181, 139, 239, 47, 211, 7, 107, 37, 73, 149, 37, 73, 109, 113, 199,
    ],
    &[
        167, 188, 201, 173, 145, 223, 133, 229, 212, 120, 213, 23, 70, 124, 41, 76, 77, 3, 233, 37,
        104, 17, 134, 179, 189, 247, 111, 97, 34, 162, 38, 52, 42, 190, 30, 70, 20, 104, 157, 68,
        24, 194, 64, 244, 126, 95, 27, 173, 11, 148, 182, 103, 180, 11, 225, 234, 149, 156, 102,
        220, 231, 93, 108, 5, 218, 213, 223, 122, 239, 246, 219, 31, 130, 76, 192, 104, 71, 161,
        189, 238, 57, 80, 86, 74, 221, 223, 165, 248, 198, 218, 202, 144, 202, 1, 66, 157, 139, 12,
        115, 67, 117, 5, 148, 222, 36, 179, 128, 52, 229, 44, 220, 155, 63, 202, 51, 69, 208, 219,
        95, 245, 82, 195, 33, 218, 226, 34, 114, 107, 62, 208, 91, 168, 135, 140, 6, 93, 15, 221, 9,
        25, 147, 208, 185, 252, 139, 15, 132, 96, 51, 28, 155, 69, 241, 240, 163, 148, 58, 18, 119,
        51, 77, 68, 120, 40, 60, 158, 253, 101, 87, 22, 148, 107, 251, 89, 208, 200, 34, 54, 219,
        210, 99, 152, 67, 161, 4, 135, 134, 247, 166, 38, 187, 214, 89, 77, 191, 106, 46, 170, 43,
        239, 230, 120, 182, 78, 224, 47, 220, 124, 190, 87, 25, 50, 126, 42, 208, 184, 186, 41, 0,
        60, 82, 125, 168, 73, 59, 45, 235, 37, 73, 250, 163, 170, 57, 167, 197, 167, 80, 17, 54,
        251, 198, 103, 74, 245, 165, 18, 101, 126, 176, 223, 175, 78, 179, 97, 127, 47,
    ],
];

/// Nikon lens ID numbers.
pub static NIKON_LENS_IDS: Lookup = Lookup {
    texts: &[
        ("00 00 00 00 00 00 00 01", "Manual Lens No CPU"),
        ("00 00 00 00 00 00 E1 12", "TC-17E II"),
        (
            "00 00 00 00 00 00 F1 0C",
            "TC-14E [II] or Sigma APO Tele Converter 1.4x EX DG or Kenko Teleplus PRO 300 DG 1.4x",
        ),
        (
            "00 00 00 00 00 00 F2 18",
            "TC-20E [II] or Sigma APO Tele Converter 2x EX DG or Kenko Teleplus PRO 300 DG 2.0x",
        ),
        ("00 00 48 48 53 53 00 01", "Loreo 40mm F11-22 3D Lens in a Cap 9005"),
        ("00 36 1C 2D 34 3C 00 06", "Tamron SP AF 11-18mm f/4.5-5.6 Di II LD Aspherical (IF) (A13)"),
        ("00 3C 1F 37 30 30 00 06", "Tokina AT-X 124 AF PRO DX (AF 12-24mm f/4)"),
        ("00 3C 2B 44 30 30 00 06", "Tokina AT-X 17-35 F4 PRO FX (AF 17-35mm f/4)"),
        ("00 3C 5C 80 30 30 00 0E", "Tokina AT-X 70-200 F4 FX VCM-S (AF 70-200mm f/4)"),
        ("00 3E 80 A0 38 3F 00 02", "Tamron SP AF 200-500mm f/5-6.3 Di LD (IF) (A08)"),
        ("00 3F 2D 80 2B 40 00 06", "Tamron AF 18-200mm f/3.5-6.3 XR Di II LD Aspherical (IF) (A14)"),
        ("00 3F 2D 80 2C 40 00 06", "Tamron AF 18-200mm f/3.5-6.3 XR Di II LD Aspherical (IF) Macro (A14)"),
        ("00 3F 80 A0 38 3F 00 02", "Tamron SP AF 200-500mm f/5-6.3 Di (A08)"),
        ("00 40 11 11 2C 2C 00 00", "Samyang 8mm f/3.5 Fish-Eye"),
        ("00 40 18 2B 2C 34 00 06", "Tokina AT-X 107 AF DX Fisheye (AF 10-17mm f/3.5-4.5)"),
        ("00 40 2A 72 2C 3C 00 06", "Tokina AT-X 16.5-135 DX (AF 16.5-135mm F3.5-5.6)"),
        ("00 40 2B 2B 2C 2C 00 02", "Tokina AT-X 17 AF PRO (AF 17mm f/3.5)"),
        ("00 40 2D 2D 2C 2C 00 00", "Carl Zeiss Distagon T* 3.5/18 ZF.2"),
        ("00 40 2D 80 2C 40 00 06", "Tamron AF 18-200mm f/3.5-6.3 XR Di II LD Aspherical (IF) Macro (A14NII)"),
        ("00 40 2D 88 2C 40 00 06", "Tamron AF 18-250mm f/3.5-6.3 Di II LD Aspherical (IF) Macro (A18NII)"),
        ("00 40 2D 88 2C 40 62 06", "Tamron AF 18-250mm f/3.5-6.3 Di II LD Aspherical (IF) Macro (A18)"),
        ("00 40 31 31 2C 2C 00 00", "Voigtlander Color Skopar 20mm F3.5 SLII Aspherical"),
        ("00 40 37 80 2C 3C 00 02", "Tokina AT-X 242 AF (AF 24-200mm f/3.5-5.6)"),
        ("00 40 64 64 2C 2C 00 00", "Voigtlander APO-Lanthar 90mm F3.5 SLII Close Focus"),
        ("00 44 60 98 34 3C 00 02", "Tokina AT-X 840 D (AF 80-400mm f/4.5-5.6)"),
        ("00 47 10 10 24 24 00 00", "Fisheye Nikkor 8mm f/2.8 AiS"),
        ("00 47 25 25 24 24 00 02", "Tamron SP AF 14mm f/2.8 Aspherical (IF) (69E)"),
        ("00 47 3C 3C 24 24 00 00", "Nikkor 28mm f/2.8 AiS"),
        ("00 47 44 44 24 24 00 06", "Tokina AT-X M35 PRO DX (AF 35mm f/2.8 Macro)"),
        ("00 47 53 80 30 3C 00 06", "Tamron AF 55-200mm f/4-5.6 Di II LD (A15)"),
        ("00 48 1C 29 24 24 00 06", "Tokina AT-X 116 PRO DX (AF 11-16mm f/2.8)"),
        ("00 48 27 27 24 24 00 00", "Carl Zeiss Distagon T* 2.8/15 ZF.2"),
        ("00 48 29 3C 24 24 00 06", "Tokina AT-X 16-28 AF PRO FX (AF 16-28mm f/2.8)"),
        ("00 48 29 50 24 24 00 06", "Tokina AT-X 165 PRO DX (AF 16-50mm f/2.8)"),
        ("00 48 32 32 24 24 00 00", "Carl Zeiss Distagon T* 2.8/21 ZF.2"),
        ("00 48 37 5C 24 24 00 06", "Tokina AT-X 24-70 F2.8 PRO FX (AF 24-70mm f/2.8)"),
        ("00 48 3C 3C 24 24 00 00", "Voigtlander Color Skopar 28mm F2.8 SL II"),
        ("00 48 3C 60 24 24 00 02", "Tokina AT-X 280 AF PRO (AF 28-80mm f/2.8)"),
        ("00 48 3C 6A 24 24 00 02", "Tamron SP AF 28-105mm f/2.8 LD Aspherical IF (176D)"),
        ("00 48 50 50 18 18 00 00", "Nikkor H 50mm f/2"),
        ("00 48 50 72 24 24 00 06", "Tokina AT-X 535 PRO DX (AF 50-135mm f/2.8)"),
        ("00 48 5C 80 30 30 00 0E", "Tokina AT-X 70-200 F4 FX VCM-S (AF 70-200mm f/4)"),
        ("00 48 5C 8E 30 3C 00 06", "Tamron AF 70-300mm f/4-5.6 Di LD Macro 1:2 (A17NII)"),
        ("00 48 68 68 24 24 00 00", "Series E 100mm f/2.8"),
        ("00 48 80 80 30 30 00 00", "Nikkor 200mm f/4 AiS"),
        ("00 49 30 48 22 2B 00 02", "Tamron SP AF 20-40mm f/2.7-3.5 (166D)"),
        ("00 4C 6A 6A 20 20 00 00", "Nikkor 105mm f/2.5 AiS"),
        ("00 4C 7C 7C 2C 2C 00 02", "Tamron SP AF 180mm f/3.5 Di Model (B01)"),
        ("00 53 2B 50 24 24 00 06", "Tamron SP AF 17-50mm f/2.8 XR Di II LD Aspherical (IF) (A16)"),
        ("00 54 2B 50 24 24 00 06", "Tamron SP AF 17-50mm f/2.8 XR Di II LD Aspherical (IF) (A16NII)"),
        ("00 54 38 38 18 18 00 00", "Carl Zeiss Distagon T* 2/25 ZF.2"),
        ("00 54 3C 3C 18 18 00 00", "Carl Zeiss Distagon T* 2/28 ZF.2"),
        ("00 54 44 44 0C 0C 00 00", "Carl Zeiss Distagon T* 1.4/35 ZF.2"),
        ("00 54 44 44 18 18 00 00", "Carl Zeiss Distagon T* 2/35 ZF.2"),
        ("00 54 48 48 18 18 00 00", "Voigtlander Ultron 40mm F2 SLII Aspherical"),
        ("00 54 50 50 0C 0C 00 00", "Carl Zeiss Planar T* 1.4/50 ZF.2"),
        ("00 54 50 50 18 18 00 00", "Carl Zeiss Makro-Planar T* 2/50 ZF.2"),
        ("00 54 53 53 0C 0C 00 00", "Zeiss Otus 1.4/55"),
        ("00 54 55 55 0C 0C 00 00", "Voigtlander Nokton 58mm F1.4 SLII"),
        ("00 54 56 56 30 30 00 00", "Coastal Optical Systems 60mm 1:4 UV-VIS-IR Macro Apo"),
        ("00 54 62 62 0C 0C 00 00", "Carl Zeiss Planar T* 1.4/85 ZF.2"),
        ("00 54 68 68 18 18 00 00", "Carl Zeiss Makro-Planar T* 2/100 ZF.2"),
        ("00 54 68 68 24 24 00 02", "Tokina AT-X M100 AF PRO D (AF 100mm f/2.8 Macro)"),
        ("00 54 72 72 18 18 00 00", "Carl Zeiss Apo Sonnar T* 2/135 ZF.2"),
        ("00 54 8E 8E 24 24 00 02", "Tokina AT-X 300 AF PRO (AF 300mm f/2.8)"),
        ("00 57 50 50 14 14 00 00", "Nikkor 50mm f/1.8 AI"),
        ("00 58 64 64 20 20 00 00", "Soligor C/D Macro MC 90mm f/2.5"),
        ("01 00 00 00 00 00 02 00", "TC-16A"),
        ("01 00 00 00 00 00 08 00", "TC-16A"),
        ("01 54 62 62 0C 0C 00 00", "Zeiss Otus 1.4/85"),
        ("01 58 50 50 14 14 02 00", "AF Nikkor 50mm f/1.8"),
        ("01 58 50 50 14 14 05 00", "AF Nikkor 50mm f/1.8"),
        ("02 2F 98 98 3D 3D 02 00", "Sigma APO 400mm F5.6"),
        ("02 34 A0 A0 44 44 02 00", "Sigma APO 500mm F7.2"),
        ("02 37 5E 8E 35 3D 02 00", "Sigma 75-300mm F4.5-5.6 APO"),
        ("02 37 A0 A0 34 34 02 00", "Sigma APO 500mm F4.5"),
        ("02 3A 37 50 31 3D 02 00", "Sigma 24-50mm F4-5.6 UC"),
        ("02 3A 5E 8E 32 3D 02 00", "Sigma 75-300mm F4.0-5.6"),
        ("02 3B 44 61 30 3D 02 00", "Sigma 35-80mm F4-5.6"),
        ("02 3B 5C 82 30 3C 02 00", "Sigma Zoom-K 70-210mm F4-5.6"),
        ("02 3C B0 B0 3C 3C 02 00", "Sigma APO 800mm F5.6"),
        ("02 3F 24 24 2C 2C 02 00", "Sigma 14mm F3.5"),
        ("02 3F 3C 5C 2D 35 02 00", "Sigma 28-70mm F3.5-4.5 UC"),
        ("02 40 44 5C 2C 34 02 00", "Exakta AF 35-70mm 1:3.5-4.5 MC"),
        ("02 40 44 73 2B 36 02 00", "Sigma 35-135mm F3.5-4.5 a"),
        ("02 40 5C 82 2C 35 02 00", "Sigma APO 70-210mm F3.5-4.5"),
        ("02 42 44 5C 2A 34 02 00", "AF Zoom-Nikkor 35-70mm f/3.3-4.5"),
        ("02 42 44 5C 2A 34 08 00", "AF Zoom-Nikkor 35-70mm f/3.3-4.5"),
        ("02 46 37 37 25 25 02 00", "Sigma 24mm F2.8 Super Wide II Macro"),
        ("02 46 3C 5C 25 25 02 00", "Sigma 28-70mm F2.8"),
        ("02 46 5C 82 25 25 02 00", "Sigma 70-210mm F2.8 APO"),
        ("02 48 50 50 24 24 02 00", "Sigma Macro 50mm F2.8"),
        ("02 48 65 65 24 24 02 00", "Sigma Macro 90mm F2.8"),
        ("02 54 3C 3C 0C 0C 00 00", "Zeiss Otus 1.4/28 ZF.2"),
        ("03 43 5C 81 35 35 02 00", "Soligor AF C/D Zoom UMCS 70-210mm 1:4.5"),
        ("03 48 5C 81 30 30 02 00", "AF Zoom-Nikkor 70-210mm f/4"),
        ("03 54 68 68 0C 0C 00 00", "Zeiss Otus 1.4/100"),
        ("04 48 3C 3C 24 24 03 00", "AF Nikkor 28mm f/2.8"),
        ("05 54 50 50 0C 0C 04 00", "AF Nikkor 50mm f/1.4"),
        ("06 3F 68 68 2C 2C 06 00", "Cosina AF 100mm F3.5 Macro"),
        ("06 54 53 53 24 24 06 00", "AF Micro-Nikkor 55mm f/2.8"),
        ("07 36 3D 5F 2C 3C 03 00", "Cosina AF Zoom 28-80mm F3.5-5.6 MC Macro"),
        ("07 3E 30 43 2D 35 03 00", "Soligor AF Zoom 19-35mm 1:3.5-4.5 MC"),
        ("07 40 2F 44 2C 34 03 02", "Tamron AF 19-35mm f/3.5-4.5 (A10)"),
        ("07 40 30 45 2D 35 03 02.1", "Tamron AF 19-35mm f/3.5-4.5 (A10)"),
        ("07 40 30 45 2D 35 03 02.2", "Voigtlander Ultragon 19-35mm F3.5-4.5 VMV"),
        ("07 40 3C 5C 2C 35 03 00", "Tokina AF 270 II (AF 28-70mm f/3.5-4.5)"),
        ("07 40 3C 62 2C 34 03 00", "AF Zoom-Nikkor 28-85mm f/3.5-4.5"),
        ("07 46 2B 44 24 30 03 02", "Tamron SP AF 17-35mm f/2.8-4 Di LD Aspherical (IF) (A05)"),
        ("07 46 3D 6A 25 2F 03 00", "Cosina AF Zoom 28-105mm F2.8-3.8 MC"),
        ("07 47 3C 5C 25 35 03 00", "Tokina AF 287 SD (AF 28-70mm f/2.8-4.5)"),
        ("07 48 3C 5C 24 24 03 00", "Tokina AT-X 287 AF (AF 28-70mm f/2.8)"),
        ("08 40 44 6A 2C 34 04 00", "AF Zoom-Nikkor 35-105mm f/3.5-4.5"),
        ("09 48 37 37 24 24 04 00", "AF Nikkor 24mm f/2.8"),
        ("0A 48 8E 8E 24 24 03 00", "AF Nikkor 300mm f/2.8 IF-ED"),
        ("0A 48 8E 8E 24 24 05 00", "AF Nikkor 300mm f/2.8 IF-ED N"),
        ("0B 3E 3D 7F 2F 3D 0E 00", "Tamron AF 28-200mm f/3.8-5.6 (71D)"),
        ("0B 3E 3D 7F 2F 3D 0E 02", "Tamron AF 28-200mm f/3.8-5.6D (171D)"),
        ("0B 48 7C 7C 24 24 05 00", "AF Nikkor 180mm f/2.8 IF-ED"),
        ("0D 40 44 72 2C 34 07 00", "AF Zoom-Nikkor 35-135mm f/3.5-4.5"),
        ("0E 48 5C 81 30 30 05 00", "AF Zoom-Nikkor 70-210mm f/4"),
        ("0E 4A 31 48 23 2D 0E 02", "Tamron SP AF 20-40mm f/2.7-3.5 (166D)"),
        ("0F 58 50 50 14 14 05 00", "AF Nikkor 50mm f/1.8 N"),
        ("10 3D 3C 60 2C 3C D2 02", "Tamron AF 28-80mm f/3.5-5.6 Aspherical (177D)"),
        ("10 48 8E 8E 30 30 08 00", "AF Nikkor 300mm f/4 IF-ED"),
        ("11 48 44 5C 24 24 08 00", "AF Zoom-Nikkor 35-70mm f/2.8"),
        ("11 48 44 5C 24 24 15 00", "AF Zoom-Nikkor 35-70mm f/2.8"),
        ("12 36 5C 81 35 3D 09 00", "Cosina AF Zoom 70-210mm F4.5-5.6 MC Macro"),
        ("12 36 69 97 35 42 09 00", "Soligor AF Zoom 100-400mm 1:4.5-6.7 MC"),
        ("12 38 69 97 35 42 09 02", "Promaster Spectrum 7 100-400mm F4.5-6.7"),
        ("12 39 5C 8E 34 3D 08 02", "Cosina AF Zoom 70-300mm F4.5-5.6 MC Macro"),
        ("12 3B 68 8D 3D 43 09 02", "Cosina AF Zoom 100-300mm F5.6-6.7 MC Macro"),
        ("12 3B 98 98 3D 3D 09 00", "Tokina AT-X 400 AF SD (AF 400mm f/5.6)"),
        ("12 3D 3C 80 2E 3C DF 02", "Tamron AF 28-200mm f/3.8-5.6 AF Aspherical LD (IF) (271D)"),
        ("12 44 5E 8E 34 3C 09 00", "Tokina AF 730 (AF 75-300mm F4.5-5.6)"),
        ("12 48 5C 81 30 3C 09 00", "AF Nikkor 70-210mm f/4-5.6"),
        ("12 4A 5C 81 31 3D 09 00", "Soligor AF C/D Auto Zoom+Macro 70-210mm 1:4-5.6 UMCS"),
        ("13 42 37 50 2A 34 0B 00", "AF Zoom-Nikkor 24-50mm f/3.3-4.5"),
        ("14 48 60 80 24 24 0B 00", "AF Zoom-Nikkor 80-200mm f/2.8 ED"),
        ("14 48 68 8E 30 30 0B 00", "Tokina AT-X 340 AF (AF 100-300mm f/4)"),
        ("14 54 60 80 24 24 0B 00", "Tokina AT-X 828 AF (AF 80-200mm f/2.8)"),
        ("15 4C 62 62 14 14 0C 00", "AF Nikkor 85mm f/1.8"),
        ("17 3C A0 A0 30 30 0F 00", "Nikkor 500mm f/4 P ED IF"),
        ("17 3C A0 A0 30 30 11 00", "Nikkor 500mm f/4 P ED IF"),
        ("18 40 44 72 2C 34 0E 00", "AF Zoom-Nikkor 35-135mm f/3.5-4.5 N"),
        ("1A 54 44 44 18 18 11 00", "AF Nikkor 35mm f/2"),
        ("1B 44 5E 8E 34 3C 10 00", "AF Zoom-Nikkor 75-300mm f/4.5-5.6"),
        ("1C 48 30 30 24 24 12 00", "AF Nikkor 20mm f/2.8"),
        ("1D 42 44 5C 2A 34 12 00", "AF Zoom-Nikkor 35-70mm f/3.3-4.5 N"),
        ("1E 54 56 56 24 24 13 00", "AF Micro-Nikkor 60mm f/2.8"),
        ("1E 5D 64 64 20 20 13 00", "Tamron SP AF 90mm f/2.5 (52E)"),
        ("1F 54 6A 6A 24 24 14 00", "AF Micro-Nikkor 105mm f/2.8"),
        ("20 3C 80 98 3D 3D 1E 02", "Tamron AF 200-400mm f/5.6 LD IF (75D)"),
        ("20 48 60 80 24 24 15 00", "AF Zoom-Nikkor 80-200mm f/2.8 ED"),
        ("20 5A 64 64 20 20 14 00", "Tamron SP AF 90mm f/2.5 Macro (152E)"),
        ("21 40 3C 5C 2C 34 16 00", "AF Zoom-Nikkor 28-70mm f/3.5-4.5"),
        ("21 56 8E 8E 24 24 14 00", "Tamron SP AF 300mm f/2.8 LD-IF (60E)"),
        ("22 48 72 72 18 18 16 00", "AF DC-Nikkor 135mm f/2"),
        ("22 53 64 64 24 24 E0 02", "Tamron SP AF 90mm f/2.8 Macro 1:1 (72E)"),
        ("23 30 BE CA 3C 48 17 00", "Zoom-Nikkor 1200-1700mm f/5.6-8 P ED IF"),
        ("24 44 60 98 34 3C 1A 02", "Tokina AT-X 840 AF-II (AF 80-400mm f/4.5-5.6)"),
        ("24 48 60 80 24 24 1A 02", "AF Zoom-Nikkor 80-200mm f/2.8D ED"),
        ("24 54 60 80 24 24 1A 02", "Tokina AT-X 828 AF PRO (AF 80-200mm f/2.8)"),
        ("25 44 44 8E 34 42 1B 02", "Tokina AF 353 (AF 35-300mm f/4.5-6.7)"),
        ("25 48 3C 5C 24 24 1B 02.1", "Tokina AT-X 270 AF PRO II (AF 28-70mm f/2.6-2.8)"),
        ("25 48 3C 5C 24 24 1B 02.2", "Tokina AT-X 287 AF PRO SV (AF 28-70mm f/2.8)"),
        ("25 48 44 5C 24 24 1B 02", "AF Zoom-Nikkor 35-70mm f/2.8D"),
        ("25 48 44 5C 24 24 3A 02", "AF Zoom-Nikkor 35-70mm f/2.8D"),
        ("25 48 44 5C 24 24 52 02", "AF Zoom-Nikkor 35-70mm f/2.8D"),
        ("26 3C 54 80 30 3C 1C 06", "Sigma 55-200mm F4-5.6 DC"),
        ("26 3C 5C 82 30 3C 1C 02", "Sigma 70-210mm F4-5.6 UC-II"),
        ("26 3C 5C 8E 30 3C 1C 02", "Sigma 70-300mm F4-5.6 DG Macro"),
        ("26 3C 98 98 3C 3C 1C 02", "Sigma APO Tele Macro 400mm F5.6"),
        ("26 3D 3C 80 2F 3D 1C 02", "Sigma 28-300mm F3.8-5.6 Aspherical"),
        ("26 3E 3C 6A 2E 3C 1C 02", "Sigma 28-105mm F3.8-5.6 UC-III Aspherical IF"),
        ("26 40 27 3F 2C 34 1C 02", "Sigma 15-30mm F3.5-4.5 EX DG Aspherical DF"),
        ("26 40 2D 44 2B 34 1C 02", "Sigma 18-35mm F3.5-4.5 Aspherical"),
        ("26 40 2D 50 2C 3C 1C 06", "Sigma 18-50mm F3.5-5.6 DC"),
        ("26 40 2D 70 2B 3C 1C 06", "Sigma 18-125mm F3.5-5.6 DC"),
        ("26 40 2D 80 2C 40 1C 06", "Sigma 18-200mm F3.5-6.3 DC"),
        ("26 40 37 5C 2C 3C 1C 02", "Sigma 24-70mm F3.5-5.6 Aspherical HF"),
        ("26 40 3C 5C 2C 34 1C 02", "AF Zoom-Nikkor 28-70mm f/3.5-4.5D"),
        ("26 40 3C 60 2C 3C 1C 02", "Sigma 28-80mm F3.5-5.6 Mini Zoom Macro II Aspherical"),
        ("26 40 3C 65 2C 3C 1C 02", "Sigma 28-90mm F3.5-5.6 Macro"),
        ("26 40 3C 80 2B 3C 1C 02", "Sigma 28-200mm F3.5-5.6 Compact Aspherical Hyperzoom Macro"),
        ("26 40 3C 80 2C 3C 1C 02", "Sigma 28-200mm F3.5-5.6 Compact Aspherical Hyperzoom Macro"),
        ("26 40 3C 8E 2C 40 1C 02", "Sigma 28-300mm F3.5-6.3 Macro"),
        ("26 40 7B A0 34 40 1C 02", "Sigma APO 170-500mm F5-6.3 Aspherical RF"),
        ("26 41 3C 8E 2C 40 1C 02", "Sigma 28-300mm F3.5-6.3 DG Macro"),
        ("26 44 73 98 34 3C 1C 02", "Sigma 135-400mm F4.5-5.6 APO Aspherical"),
        ("26 45 68 8E 34 42 1C 02", "Sigma 100-300mm F4.5-6.7 DL"),
        ("26 48 11 11 30 30 1C 02", "Sigma 8mm F4 EX Circular Fisheye"),
        ("26 48 27 27 24 24 1C 02", "Sigma 15mm F2.8 EX Diagonal Fisheye"),
        ("26 48 2D 50 24 24 1C 06", "Sigma 18-50mm F2.8 EX DC"),
        ("26 48 31 49 24 24 1C 02", "Sigma 20-40mm F2.8"),
        ("26 48 37 56 24 24 1C 02", "Sigma 24-60mm F2.8 EX DG"),
        ("26 48 3C 5C 24 24 1C 06", "Sigma 28-70mm F2.8 EX DG"),
        ("26 48 3C 5C 24 30 1C 02", "Sigma 28-70mm F2.8-4 DG"),
        ("26 48 3C 6A 24 30 1C 02", "Sigma 28-105mm F2.8-4 Aspherical"),
        ("26 48 8E 8E 30 30 1C 02", "Sigma APO Tele Macro 300mm F4"),
        ("26 54 2B 44 24 30 1C 02", "Sigma 17-35mm F2.8-4 EX Aspherical"),
        ("26 54 37 5C 24 24 1C 02", "Sigma 24-70mm F2.8 EX DG Macro"),
        ("26 54 37 73 24 34 1C 02", "Sigma 24-135mm F2.8-4.5"),
        ("26 54 3C 5C 24 24 1C 02", "Sigma 28-70mm F2.8 EX"),
        ("26 58 31 31 14 14 1C 02", "Sigma 20mm F1.8 EX DG Aspherical RF"),
        ("26 58 37 37 14 14 1C 02", "Sigma 24mm F1.8 EX DG Aspherical Macro"),
        ("26 58 3C 3C 14 14 1C 02", "Sigma 28mm F1.8 EX DG Aspherical Macro"),
        ("27 48 8E 8E 24 24 1D 02", "AF-I Nikkor 300mm f/2.8D IF-ED"),
        ("27 48 8E 8E 24 24 E1 02", "AF-I Nikkor 300mm f/2.8D IF-ED + TC-17E"),
        ("27 48 8E 8E 24 24 F1 02", "AF-I Nikkor 300mm f/2.8D IF-ED + TC-14E"),
        ("27 48 8E 8E 24 24 F2 02", "AF-I Nikkor 300mm f/2.8D IF-ED + TC-20E"),
        ("27 48 8E 8E 30 30 1D 02", "Tokina AT-X 304 AF (AF 300mm f/4.0)"),
        ("27 54 8E 8E 24 24 1D 02", "Tamron SP AF 300mm f/2.8 LD-IF (360E)"),
        ("28 3C A6 A6 30 30 1D 02", "AF-I Nikkor 600mm f/4D IF-ED"),
        ("28 3C A6 A6 30 30 E1 02", "AF-I Nikkor 600mm f/4D IF-ED + TC-17E"),
        ("28 3C A6 A6 30 30 F1 02", "AF-I Nikkor 600mm f/4D IF-ED + TC-14E"),
        ("28 3C A6 A6 30 30 F2 02", "AF-I Nikkor 600mm f/4D IF-ED + TC-20E"),
        ("2A 54 3C 3C 0C 0C 26 02", "AF Nikkor 28mm f/1.4D"),
        ("2B 3C 44 60 30 3C 1F 02", "AF Zoom-Nikkor 35-80mm f/4-5.6D"),
        ("2C 48 6A 6A 18 18 27 02", "AF DC-Nikkor 105mm f/2D"),
        ("2D 48 80 80 30 30 21 02", "AF Micro-Nikkor 200mm f/4D IF-ED"),
        ("2E 48 5C 82 30 3C 22 02", "AF Nikkor 70-210mm f/4-5.6D"),
        ("2E 48 5C 82 30 3C 28 02", "AF Nikkor 70-210mm f/4-5.6D"),
        ("2F 40 30 44 2C 34 29 02.1", "Tokina AF 235 II (AF 20-35mm f/3.5-4.5)"),
        ("2F 40 30 44 2C 34 29 02.2", "Tokina AF 193 (AF 19-35mm f/3.5-4.5)"),
        ("2F 48 30 44 24 24 29 02.1", "AF Zoom-Nikkor 20-35mm f/2.8D IF"),
        ("2F 48 30 44 24 24 29 02.2", "Tokina AT-X 235 AF PRO (AF 20-35mm f/2.8)"),
        ("30 48 98 98 24 24 24 02", "AF-I Nikkor 400mm f/2.8D IF-ED"),
        ("30 48 98 98 24 24 E1 02", "AF-I Nikkor 400mm f/2.8D IF-ED + TC-17E"),
        ("30 48 98 98 24 24 F1 02", "AF-I Nikkor 400mm f/2.8D IF-ED + TC-14E"),
        ("30 48 98 98 24 24 F2 02", "AF-I Nikkor 400mm f/2.8D IF-ED + TC-20E"),
        ("31 54 56 56 24 24 25 02", "AF Micro-Nikkor 60mm f/2.8D"),
        ("32 53 64 64 24 24 35 02", "Tamron SP AF 90mm f/2.8 [Di] Macro 1:1 (172E/272E)"),
        ("32 54 50 50 24 24 35 02", "Sigma Macro 50mm F2.8 EX DG"),
        ("32 54 6A 6A 24 24 35 02.1", "AF Micro-Nikkor 105mm f/2.8D"),
        ("32 54 6A 6A 24 24 35 02.2", "Sigma Macro 105mm F2.8 EX DG"),
        ("33 48 2D 2D 24 24 31 02", "AF Nikkor 18mm f/2.8D"),
        ("33 54 3C 5E 24 24 62 02", "Tamron SP AF 28-75mm f/2.8 XR Di LD Aspherical (IF) Macro (A09)"),
        ("34 48 29 29 24 24 32 02", "AF Fisheye Nikkor 16mm f/2.8D"),
        ("35 3C A0 A0 30 30 33 02", "AF-I Nikkor 500mm f/4D IF-ED"),
        ("35 3C A0 A0 30 30 E1 02", "AF-I Nikkor 500mm f/4D IF-ED + TC-17E"),
        ("35 3C A0 A0 30 30 F1 02", "AF-I Nikkor 500mm f/4D IF-ED + TC-14E"),
        ("35 3C A0 A0 30 30 F2 02", "AF-I Nikkor 500mm f/4D IF-ED + TC-20E"),
        ("36 48 37 37 24 24 34 02", "AF Nikkor 24mm f/2.8D"),
        ("37 48 30 30 24 24 36 02", "AF Nikkor 20mm f/2.8D"),
        ("38 4C 62 62 14 14 37 02", "AF Nikkor 85mm f/1.8D"),
        ("3A 40 3C 5C 2C 34 39 02", "AF Zoom-Nikkor 28-70mm f/3.5-4.5D"),
        ("3B 48 44 5C 24 24 3A 02", "AF Zoom-Nikkor 35-70mm f/2.8D N"),
        ("3C 48 60 80 24 24 3B 02", "AF Zoom-Nikkor 80-200mm f/2.8D ED"),
        ("3D 3C 44 60 30 3C 3E 02", "AF Zoom-Nikkor 35-80mm f/4-5.6D"),
        ("3E 48 3C 3C 24 24 3D 02", "AF Nikkor 28mm f/2.8D"),
        ("3F 40 44 6A 2C 34 45 02", "AF Zoom-Nikkor 35-105mm f/3.5-4.5D"),
        ("41 48 7C 7C 24 24 43 02", "AF Nikkor 180mm f/2.8D IF-ED"),
        ("42 54 44 44 18 18 44 02", "AF Nikkor 35mm f/2D"),
        ("43 54 50 50 0C 0C 46 02", "AF Nikkor 50mm f/1.4D"),
        ("44 44 60 80 34 3C 47 02", "AF Zoom-Nikkor 80-200mm f/4.5-5.6D"),
        ("45 3D 3C 60 2C 3C 48 02", "Tamron AF 28-80mm f/3.5-5.6 Aspherical (177D)"),
        ("45 40 3C 60 2C 3C 48 02", "AF Zoom-Nikkor 28-80mm f/3.5-5.6D"),
        ("45 41 37 72 2C 3C 48 02", "Tamron SP AF 24-135mm f/3.5-5.6 AD Aspherical (IF) Macro (190D)"),
        ("46 3C 44 60 30 3C 49 02", "AF Zoom-Nikkor 35-80mm f/4-5.6D N"),
        ("47 42 37 50 2A 34 4A 02", "AF Zoom-Nikkor 24-50mm f/3.3-4.5D"),
        ("48 38 1F 37 34 3C 4B 06", "Sigma 12-24mm F4.5-5.6 EX DG Aspherical HSM"),
        ("48 3C 19 31 30 3C 4B 06", "Sigma 10-20mm F4-5.6 EX DC HSM"),
        ("48 3C 50 A0 30 40 4B 02", "Sigma 50-500mm F4-6.3 EX APO RF HSM"),
        ("48 3C 8E B0 3C 3C 4B 02", "Sigma APO 300-800mm F5.6 EX DG HSM"),
        ("48 3C B0 B0 3C 3C 4B 02", "Sigma APO 800mm F5.6 EX HSM"),
        ("48 44 A0 A0 34 34 4B 02", "Sigma APO 500mm F4.5 EX HSM"),
        ("48 48 24 24 24 24 4B 02", "Sigma 14mm F2.8 EX Aspherical HSM"),
        ("48 48 2B 44 24 30 4B 06", "Sigma 17-35mm F2.8-4 EX DG  Aspherical HSM"),
        ("48 48 68 8E 30 30 4B 02", "Sigma APO 100-300mm F4 EX IF HSM"),
        ("48 48 76 76 24 24 4B 06", "Sigma APO Macro 150mm F2.8 EX DG HSM"),
        ("48 48 8E 8E 24 24 4B 02", "AF-S Nikkor 300mm f/2.8D IF-ED"),
        ("48 48 8E 8E 24 24 E1 02", "AF-S Nikkor 300mm f/2.8D IF-ED + TC-17E"),
        ("48 48 8E 8E 24 24 F1 02", "AF-S Nikkor 300mm f/2.8D IF-ED + TC-14E"),
        ("48 48 8E 8E 24 24 F2 02", "AF-S Nikkor 300mm f/2.8D IF-ED + TC-20E"),
        ("48 4C 7C 7C 2C 2C 4B 02", "Sigma APO Macro 180mm F3.5 EX DG HSM"),
        ("48 4C 7D 7D 2C 2C 4B 02", "Sigma APO Macro 180mm F3.5 EX DG HSM"),
        ("48 54 3E 3E 0C 0C 4B 06", "Sigma 30mm F1.4 EX DC HSM"),
        ("48 54 5C 80 24 24 4B 02", "Sigma 70-200mm F2.8 EX APO IF HSM"),
        ("48 54 6F 8E 24 24 4B 02", "Sigma APO 120-300mm F2.8 EX DG HSM"),
        ("48 54 8E 8E 24 24 4B 02", "Sigma APO 300mm F2.8 EX DG HSM"),
        ("49 3C A6 A6 30 30 4C 02", "AF-S Nikkor 600mm f/4D IF-ED"),
        ("49 3C A6 A6 30 30 E1 02", "AF-S Nikkor 600mm f/4D IF-ED + TC-17E"),
        ("49 3C A6 A6 30 30 F1 02", "AF-S Nikkor 600mm f/4D IF-ED + TC-14E"),
        ("49 3C A6 A6 30 30 F2 02", "AF-S Nikkor 600mm f/4D IF-ED + TC-20E"),
        ("4A 40 11 11 2C 0C 4D 02", "Samyang 8mm f/3.5 Fish-Eye CS"),
        ("4A 48 1E 1E 24 0C 4D 02", "Samyang 12mm f/2.8 ED AS NCS Fish-Eye"),
        ("4A 48 24 24 24 0C 4D 02.1", "Samyang 10mm f/2.8 ED AS NCS CS"),
        ("4A 48 24 24 24 0C 4D 02.2", "Samyang AE 14mm f/2.8 ED AS IF UMC"),
        ("4A 4C 24 24 1E 6C 4D 06", "Samyang 14mm f/2.4 Premium"),
        ("4A 54 29 29 18 0C 4D 02", "Samyang 16mm f/2.0 ED AS UMC CS"),
        ("4A 54 62 62 0C 0C 4D 02", "AF Nikkor 85mm f/1.4D IF"),
        ("4A 58 30 30 14 0C 4D 02", "Rokinon 20mm f/1.8 ED AS UMC"),
        ("4A 60 36 36 0C 0C 4D 02", "Samyang 24mm f/1.4 ED AS UMC"),
        ("4A 60 44 44 0C 0C 4D 02", "Samyang 35mm f/1.4 AS UMC"),
        ("4A 60 62 62 0C 0C 4D 02", "Samyang AE 85mm f/1.4 AS IF UMC"),
        ("4B 3C A0 A0 30 30 4E 02", "AF-S Nikkor 500mm f/4D IF-ED"),
        ("4B 3C A0 A0 30 30 E1 02", "AF-S Nikkor 500mm f/4D IF-ED + TC-17E"),
        ("4B 3C A0 A0 30 30 F1 02", "AF-S Nikkor 500mm f/4D IF-ED + TC-14E"),
        ("4B 3C A0 A0 30 30 F2 02", "AF-S Nikkor 500mm f/4D IF-ED + TC-20E"),
        ("4C 40 37 6E 2C 3C 4F 02", "AF Zoom-Nikkor 24-120mm f/3.5-5.6D IF"),
        ("4D 3E 3C 80 2E 3C 62 02", "Tamron AF 28-200mm f/3.8-5.6 XR Aspherical (IF) Macro (A03N)"),
        ("4D 40 3C 80 2C 3C 62 02", "AF Zoom-Nikkor 28-200mm f/3.5-5.6D IF"),
        ("4D 41 3C 8E 2B 40 62 02", "Tamron AF 28-300mm f/3.5-6.3 XR Di LD Aspherical (IF) (A061)"),
        ("4D 41 3C 8E 2C 40 62 02", "Tamron AF 28-300mm f/3.5-6.3 XR LD Aspherical (IF) (185D)"),
        ("4E 48 72 72 18 18 51 02", "AF DC-Nikkor 135mm f/2D"),
        ("4F 40 37 5C 2C 3C 53 06", "IX-Nikkor 24-70mm f/3.5-5.6"),
        ("50 48 56 7C 30 3C 54 06", "IX-Nikkor 60-180mm f/4-5.6"),
        ("52 54 44 44 18 18 00 00", "Zeiss Milvus 35mm f/2"),
        ("53 48 60 80 24 24 57 02", "AF Zoom-Nikkor 80-200mm f/2.8D ED"),
        ("53 48 60 80 24 24 60 02", "AF Zoom-Nikkor 80-200mm f/2.8D ED"),
        ("53 54 50 50 0C 0C 00 00", "Zeiss Milvus 50mm f/1.4"),
        ("54 44 5C 7C 34 3C 58 02", "AF Zoom-Micro Nikkor 70-180mm f/4.5-5.6D ED"),
        ("54 44 5C 7C 34 3C 61 02", "AF Zoom-Micro Nikkor 70-180mm f/4.5-5.6D ED"),
        ("54 54 50 50 18 18 00 00", "Zeiss Milvus 50mm f/2 Macro"),
        ("55 54 62 62 0C 0C 00 00", "Zeiss Milvus 85mm f/1.4"),
        ("56 3C 5C 8E 30 3C 1C 02", "Sigma 70-300mm F4-5.6 APO Macro Super II"),
        ("56 48 5C 8E 30 3C 5A 02", "AF Zoom-Nikkor 70-300mm f/4-5.6D ED"),
        ("56 54 68 68 18 18 00 00", "Zeiss Milvus 100mm f/2 Macro"),
        ("59 48 98 98 24 24 5D 02", "AF-S Nikkor 400mm f/2.8D IF-ED"),
        ("59 48 98 98 24 24 E1 02", "AF-S Nikkor 400mm f/2.8D IF-ED + TC-17E"),
        ("59 48 98 98 24 24 F1 02", "AF-S Nikkor 400mm f/2.8D IF-ED + TC-14E"),
        ("59 48 98 98 24 24 F2 02", "AF-S Nikkor 400mm f/2.8D IF-ED + TC-20E"),
        ("5A 3C 3E 56 30 3C 5E 06", "IX-Nikkor 30-60mm f/4-5.6"),
        ("5B 44 56 7C 34 3C 5F 06", "IX-Nikkor 60-180mm f/4.5-5.6"),
        ("5D 48 3C 5C 24 24 63 02", "AF-S Zoom-Nikkor 28-70mm f/2.8D IF-ED"),
        ("5E 48 60 80 24 24 64 02", "AF-S Zoom-Nikkor 80-200mm f/2.8D IF-ED"),
        ("5F 40 3C 6A 2C 34 65 02", "AF Zoom-Nikkor 28-105mm f/3.5-4.5D IF"),
        ("60 40 3C 60 2C 3C 66 02", "AF Zoom-Nikkor 28-80mm f/3.5-5.6D"),
        ("61 44 5E 86 34 3C 67 02", "AF Zoom-Nikkor 75-240mm f/4.5-5.6D"),
        ("63 48 2B 44 24 24 68 02", "AF-S Nikkor 17-35mm f/2.8D IF-ED"),
        ("64 00 62 62 24 24 6A 02", "PC Micro-Nikkor 85mm f/2.8D"),
        ("65 44 60 98 34 3C 6B 0A", "AF VR Zoom-Nikkor 80-400mm f/4.5-5.6D ED"),
        ("66 40 2D 44 2C 34 6C 02", "AF Zoom-Nikkor 18-35mm f/3.5-4.5D IF-ED"),
        ("67 48 37 62 24 30 6D 02", "AF Zoom-Nikkor 24-85mm f/2.8-4D IF"),
        ("67 54 37 5C 24 24 1C 02", "Sigma 24-70mm F2.8 EX DG Macro"),
        ("68 42 3C 60 2A 3C 6E 06", "AF Zoom-Nikkor 28-80mm f/3.3-5.6G"),
        ("69 47 5C 8E 30 3C 00 02", "Tamron AF 70-300mm f/4-5.6 Di LD Macro 1:2 (A17N)"),
        ("69 48 5C 8E 30 3C 6F 02", "Tamron AF 70-300mm f/4-5.6 LD Macro 1:2 (572D/772D)"),
        ("69 48 5C 8E 30 3C 6F 06", "AF Zoom-Nikkor 70-300mm f/4-5.6G"),
        ("6A 48 8E 8E 30 30 70 02", "AF-S Nikkor 300mm f/4D IF-ED"),
        ("6B 48 24 24 24 24 71 02", "AF Nikkor ED 14mm f/2.8D"),
        ("6D 48 8E 8E 24 24 73 02", "AF-S Nikkor 300mm f/2.8D IF-ED II"),
        ("6E 48 98 98 24 24 74 02", "AF-S Nikkor 400mm f/2.8D IF-ED II"),
        ("6F 3C A0 A0 30 30 75 02", "AF-S Nikkor 500mm f/4D IF-ED II"),
        ("70 3C A6 A6 30 30 76 02", "AF-S Nikkor 600mm f/4D IF-ED II"),
        ("71 48 64 64 24 24 00 00", "Voigtlander APO-Skopar 90mm F2.8 SL IIs"),
        ("72 48 4C 4C 24 24 77 00", "Nikkor 45mm f/2.8 P"),
        ("74 40 37 62 2C 34 78 06", "AF-S Zoom-Nikkor 24-85mm f/3.5-4.5G IF-ED"),
        ("75 40 3C 68 2C 3C 79 06", "AF Zoom-Nikkor 28-100mm f/3.5-5.6G"),
        ("76 58 50 50 14 14 7A 02", "AF Nikkor 50mm f/1.8D"),
        ("77 44 60 98 34 3C 7B 0E", "Sigma 80-400mm F4.5-5.6 APO DG D OS"),
        ("77 44 61 98 34 3C 7B 0E", "Sigma 80-400mm F4.5-5.6 EX OS"),
        ("77 48 5C 80 24 24 7B 0E", "AF-S VR Zoom-Nikkor 70-200mm f/2.8G IF-ED"),
        ("78 40 37 6E 2C 3C 7C 0E", "AF-S VR Zoom-Nikkor 24-120mm f/3.5-5.6G IF-ED"),
        ("79 40 11 11 2C 2C 1C 06", "Sigma 8mm F3.5 EX Circular Fisheye"),
        ("79 40 3C 80 2C 3C 7F 06", "AF Zoom-Nikkor 28-200mm f/3.5-5.6G IF-ED"),
        ("79 48 3C 5C 24 24 1C 06", "Sigma 28-70mm F2.8 EX DG"),
        ("79 48 5C 5C 24 24 1C 06", "Sigma Macro 70mm F2.8 EX DG"),
        ("79 54 31 31 0C 0C 4B 06", "Sigma 20mm F1.4 DG HSM | A"),
        ("7A 3B 53 80 30 3C 4B 06", "Sigma 55-200mm F4-5.6 DC HSM"),
        ("7A 3C 1F 37 30 30 7E 06.1", "AF-S DX Zoom-Nikkor 12-24mm f/4G IF-ED"),
        ("7A 3C 1F 37 30 30 7E 06.2", "Tokina AT-X 124 AF PRO DX II (AF 12-24mm f/4)"),
        ("7A 3C 1F 3C 30 30 7E 06", "Tokina AT-X 12-28 PRO DX (AF 12-28mm f/4)"),
        ("7A 40 2D 50 2C 3C 4B 06", "Sigma 18-50mm F3.5-5.6 DC HSM"),
        ("7A 40 2D 80 2C 40 4B 0E", "Sigma 18-200mm F3.5-6.3 DC OS HSM"),
        ("7A 47 2B 5C 24 34 4B 06", "Sigma 17-70mm F2.8-4.5 DC Macro Asp. IF HSM"),
        ("7A 47 50 76 24 24 4B 06", "Sigma 50-150mm F2.8 EX APO DC HSM"),
        ("7A 48 1C 29 24 24 7E 06", "Tokina AT-X 116 PRO DX II (AF 11-16mm f/2.8)"),
        ("7A 48 1C 30 24 24 7E 06", "Tokina AT-X 11-20 F2.8 PRO DX (AF 11-20mm f/2.8)"),
        ("7A 48 2B 5C 24 34 4B 06", "Sigma 17-70mm F2.8-4.5 DC Macro Asp. IF HSM"),
        ("7A 48 2D 50 24 24 4B 06", "Sigma 18-50mm F2.8 EX DC Macro"),
        ("7A 48 5C 80 24 24 4B 06", "Sigma 70-200mm F2.8 EX APO DG Macro HSM II"),
        ("7A 54 6E 8E 24 24 4B 02", "Sigma APO 120-300mm F2.8 EX DG HSM"),
        ("7B 48 37 44 18 18 4B 06", "Sigma 24-35mm F2.0 DG HSM | A"),
        ("7B 48 80 98 30 30 80 0E", "AF-S VR Zoom-Nikkor 200-400mm f/4G IF-ED"),
        ("7C 54 2B 50 24 24 00 06", "Tamron SP AF 17-50mm f/2.8 XR Di II LD Aspherical (IF) (A16)"),
        ("7D 48 2B 53 24 24 82 06", "AF-S DX Zoom-Nikkor 17-55mm f/2.8G IF-ED"),
        ("7E 54 37 37 0C 0C 4B 06", "Sigma 24mm F1.4 DG HSM | A"),
        ("7F 40 2D 5C 2C 34 84 06", "AF-S DX Zoom-Nikkor 18-70mm f/3.5-4.5G IF-ED"),
        ("7F 48 2B 5C 24 34 1C 06", "Sigma 17-70mm F2.8-4.5 DC Macro Asp. IF"),
        ("7F 48 2D 50 24 24 1C 06", "Sigma 18-50mm F2.8 EX DC Macro"),
        ("80 48 1A 1A 24 24 85 06", "AF DX Fisheye-Nikkor 10.5mm f/2.8G ED"),
        ("80 48 1C 29 24 24 7A 06", "Tokina atx-i 11-16mm F2.8 CF"),
        ("81 34 76 A6 38 40 4B 0E", "Sigma 150-600mm F5-6.3 DG OS HSM | S"),
        ("81 54 80 80 18 18 86 0E", "AF-S VR Nikkor 200mm f/2G IF-ED"),
        ("82 34 76 A6 38 40 4B 0E", "Sigma 150-600mm F5-6.3 DG OS HSM | C"),
        ("82 48 8E 8E 24 24 87 0E", "AF-S VR Nikkor 300mm f/2.8G IF-ED"),
        ("83 00 B0 B0 5A 5A 88 04", "FSA-L2, EDG 65, 800mm F13 G"),
        ("87 2C 2D 8E 2C 40 4B 0E", "Sigma 18-300mm F3.5-6.3 DC Macro HSM"),
        ("88 54 50 50 0C 0C 4B 06", "Sigma 50mm F1.4 DG HSM | A"),
        ("89 30 2D 80 2C 40 4B 0E", "Sigma 18-200mm F3.5-6.3 DC Macro OS HS | C"),
        ("89 3C 53 80 30 3C 8B 06", "AF-S DX Zoom-Nikkor 55-200mm f/4-5.6G ED"),
        ("8A 3C 37 6A 30 30 4B 0E", "Sigma 24-105mm F4 DG OS HSM"),
        ("8A 54 6A 6A 24 24 8C 0E", "AF-S VR Micro-Nikkor 105mm f/2.8G IF-ED"),
        ("8B 40 2D 80 2C 3C 8D 0E", "AF-S DX VR Zoom-Nikkor 18-200mm f/3.5-5.6G IF-ED"),
        ("8B 40 2D 80 2C 3C FD 0E", "AF-S DX VR Zoom-Nikkor 18-200mm f/3.5-5.6G IF-ED [II]"),
        ("8B 48 1C 30 24 24 85 06", "Tokina AT-X 11-20 F2.8 PRO DX (AF 11-20mm f/2.8)"),
        ("8B 4C 2D 44 14 14 4B 06", "Sigma 18-35mm F1.8 DC HSM"),
        ("8C 40 2D 53 2C 3C 8E 06", "AF-S DX Zoom-Nikkor 18-55mm f/3.5-5.6G ED"),
        ("8C 48 29 3C 24 24 86 06", "Tokina opera 16-28mm F2.8 FF"),
        ("8D 44 5C 8E 34 3C 8F 0E", "AF-S VR Zoom-Nikkor 70-300mm f/4.5-5.6G IF-ED"),
        ("8D 48 6E 8E 24 24 4B 0E", "Sigma 120-300mm F2.8 DG OS HSM Sports"),
        ("8D 54 68 68 24 24 87 02", "Tokina AT-X PRO 100mm F2.8 D Macro"),
        ("8E 3C 2B 5C 24 30 4B 0E", "Sigma 17-70mm F2.8-4 DC Macro OS HSM | C"),
        ("8F 40 2D 72 2C 3C 91 06", "AF-S DX Zoom-Nikkor 18-135mm f/3.5-5.6G IF-ED"),
        ("8F 48 2B 50 24 24 4B 0E", "Sigma 17-50mm F2.8 EX DC OS HSM"),
        ("90 3B 53 80 30 3C 92 0E", "AF-S DX VR Zoom-Nikkor 55-200mm f/4-5.6G IF-ED"),
        ("90 40 2D 80 2C 40 4B 0E", "Sigma 18-200mm F3.5-6.3 II DC OS HSM"),
        ("91 54 44 44 0C 0C 4B 06", "Sigma 35mm F1.4 DG HSM"),
        ("92 2C 2D 88 2C 40 4B 0E", "Sigma 18-250mm F3.5-6.3 DC Macro OS HSM"),
        ("92 48 24 37 24 24 94 06", "AF-S Zoom-Nikkor 14-24mm f/2.8G ED"),
        ("93 48 37 5C 24 24 95 06", "AF-S Zoom-Nikkor 24-70mm f/2.8G ED"),
        ("94 40 2D 53 2C 3C 96 06", "AF-S DX Zoom-Nikkor 18-55mm f/3.5-5.6G ED II"),
        ("94 48 7C 7C 24 24 4B 0E", "Sigma APO Macro 180mm F2.8 EX DG OS HSM"),
        ("95 00 37 37 2C 2C 97 06", "PC-E Nikkor 24mm f/3.5D ED"),
        ("95 4C 37 37 2C 2C 97 02", "PC-E Nikkor 24mm f/3.5D ED"),
        ("96 38 1F 37 34 3C 4B 06", "Sigma 12-24mm F4.5-5.6 II DG HSM"),
        ("96 48 98 98 24 24 98 0E", "AF-S VR Nikkor 400mm f/2.8G ED"),
        ("97 3C A0 A0 30 30 99 0E", "AF-S VR Nikkor 500mm f/4G ED"),
        ("97 48 6A 6A 24 24 4B 0E", "Sigma Macro 105mm F2.8 EX DG OS HSM"),
        ("98 3C A6 A6 30 30 9A 0E", "AF-S VR Nikkor 600mm f/4G ED"),
        ("98 48 50 76 24 24 4B 0E", "Sigma 50-150mm F2.8 EX APO DC OS HSM"),
        ("99 40 29 62 2C 3C 9B 0E", "AF-S DX VR Zoom-Nikkor 16-85mm f/3.5-5.6G ED"),
        ("99 48 76 76 24 24 4B 0E", "Sigma APO Macro 150mm F2.8 EX DG OS HSM"),
        ("9A 40 2D 53 2C 3C 9C 0E", "AF-S DX VR Zoom-Nikkor 18-55mm f/3.5-5.6G"),
        ("9A 4C 50 50 14 14 9C 06", "Yongnuo YN50mm F1.8N"),
        ("9B 00 4C 4C 24 24 9D 06", "PC-E Micro Nikkor 45mm f/2.8D ED"),
        ("9B 54 4C 4C 24 24 9D 02", "PC-E Micro Nikkor 45mm f/2.8D ED"),
        ("9B 54 62 62 0C 0C 4B 06", "Sigma 85mm F1.4 EX DG HSM"),
        ("9C 48 5C 80 24 24 4B 0E", "Sigma 70-200mm F2.8 EX DG OS HSM"),
        ("9C 54 56 56 24 24 9E 06", "AF-S Micro Nikkor 60mm f/2.8G ED"),
        ("9D 00 62 62 24 24 9F 06", "PC-E Micro Nikkor 85mm f/2.8D"),
        ("9D 48 2B 50 24 24 4B 0E", "Sigma 17-50mm F2.8 EX DC OS HSM"),
        ("9D 54 62 62 24 24 9F 02", "PC-E Micro Nikkor 85mm f/2.8D"),
        ("9E 38 11 29 34 3C 4B 06", "Sigma 8-16mm F4.5-5.6 DC HSM"),
        ("9E 40 2D 6A 2C 3C A0 0E", "AF-S DX VR Zoom-Nikkor 18-105mm f/3.5-5.6G ED"),
        ("9F 37 50 A0 34 40 4B 0E", "Sigma 50-500mm F4.5-6.3 DG OS HSM"),
        ("9F 48 48 48 24 24 A1 06", "Yongnuo YN40mm F2.8N"),
        ("9F 4C 44 44 18 18 A1 06", "Yongnuo YN35mm F2"),
        ("9F 4D 50 50 14 14 A0 06", "Yongnuo YN50mm F1.8N"),
        ("9F 54 68 68 18 18 A2 06", "Yongnuo YN100mm F2N"),
        ("9F 58 44 44 14 14 A1 06", "AF-S DX Nikkor 35mm f/1.8G"),
        ("A0 37 5C 8E 34 3C A2 06", "Sony FE 70-300mm F4.5-5.6 G OSS"),
        ("A0 40 2D 53 2C 3C CA 0E", "AF-P DX Nikkor 18-55mm f/3.5-5.6G VR"),
        ("A0 40 2D 53 2C 3C CA 8E", "AF-P DX Nikkor 18-55mm f/3.5-5.6G"),
        ("A0 40 2D 74 2C 3C BB 0E", "AF-S DX Nikkor 18-140mm f/3.5-5.6G ED VR"),
        ("A0 48 2A 5C 24 30 4B 0E", "Sigma 17-70mm F2.8-4 DC Macro OS HSM"),
        ("A0 54 50 50 0C 0C A2 06", "AF-S Nikkor 50mm f/1.4G"),
        ("A0 56 44 44 14 14 A2 06", "Sony FE 35mm F1.8"),
        ("A1 40 18 37 2C 34 A3 06", "AF-S DX Nikkor 10-24mm f/3.5-4.5G ED"),
        ("A1 40 2D 53 2C 3C CB 86", "AF-P DX Nikkor 18-55mm f/3.5-5.6G"),
        ("A1 41 19 31 2C 2C 4B 06", "Sigma 10-20mm F3.5 EX DC HSM"),
        ("A1 48 6E 8E 24 24 DB 4E", "AF-S Nikkor 120-300mm f/2.8E FL ED SR VR"),
        ("A1 54 55 55 0C 0C BC 06", "AF-S Nikkor 58mm f/1.4G"),
        ("A2 38 5C 8E 34 40 CD 86", "AF-P DX Nikkor 70-300mm f/4.5-6.3G VR"),
        ("A2 40 2D 53 2C 3C BD 0E", "AF-S DX Nikkor 18-55mm f/3.5-5.6G VR II"),
        ("A2 48 5C 80 24 24 A4 0E", "AF-S Nikkor 70-200mm f/2.8G ED VR II"),
        ("A3 38 5C 8E 34 40 CE 0E", "AF-P DX Nikkor 70-300mm f/4.5-6.3G ED"),
        ("A3 38 5C 8E 34 40 CE 8E", "AF-P DX Nikkor 70-300mm f/4.5-6.3G ED VR"),
        ("A3 3C 29 44 30 30 A5 0E", "AF-S Nikkor 16-35mm f/4G ED VR"),
        ("A3 3C 5C 8E 30 3C 4B 0E", "Sigma 70-300mm F4-5.6 DG OS"),
        ("A4 40 2D 8E 2C 40 BF 0E", "AF-S DX Nikkor 18-300mm f/3.5-6.3G ED VR"),
        ("A4 47 2D 50 24 34 4B 0E", "Sigma 18-50mm F2.8-4.5 DC OS HSM"),
        ("A4 48 5C 80 24 24 CF 0E", "AF-S Nikkor 70-200mm f/2.8E FL ED VR"),
        ("A4 48 5C 80 24 24 CF 4E", "AF-S Nikkor 70-200mm f/2.8E FL ED VR"),
        ("A4 54 37 37 0C 0C A6 06", "AF-S Nikkor 24mm f/1.4G ED"),
        ("A5 40 2D 88 2C 40 4B 0E", "Sigma 18-250mm F3.5-6.3 DC OS HSM"),
        ("A5 40 3C 8E 2C 3C A7 0E", "AF-S Nikkor 28-300mm f/3.5-5.6G ED VR"),
        ("A5 4C 44 44 14 14 C0 06", "AF-S Nikkor 35mm f/1.8G ED"),
        ("A5 54 6A 6A 0C 0C D0 06", "AF-S Nikkor 105mm f/1.4E ED"),
        ("A5 54 6A 6A 0C 0C D0 46", "AF-S Nikkor 105mm f/1.4E ED"),
        ("A6 48 2F 2F 30 30 D1 06", "PC Nikkor 19mm f/4E ED"),
        ("A6 48 2F 2F 30 30 D1 46", "PC Nikkor 19mm f/4E ED"),
        ("A6 48 37 5C 24 24 4B 06", "Sigma 24-70mm F2.8 IF EX DG HSM"),
        ("A6 48 8E 8E 24 24 A8 0E", "AF-S Nikkor 300mm f/2.8G IF-ED VR II"),
        ("A6 48 98 98 24 24 C1 0E", "AF-S Nikkor 400mm f/2.8E FL ED VR"),
        ("A7 3C 53 80 30 3C C2 0E", "AF-S DX Nikkor 55-200mm f/4-5.6G ED VR II"),
        ("A7 40 11 26 2C 34 D2 06", "AF-S Fisheye Nikkor 8-15mm f/3.5-4.5E ED"),
        ("A7 40 11 26 2C 34 D2 46", "AF-S Fisheye Nikkor 8-15mm f/3.5-4.5E ED"),
        ("A7 49 80 A0 24 24 4B 06", "Sigma APO 200-500mm F2.8 EX DG"),
        ("A7 4B 62 62 2C 2C A9 0E", "AF-S DX Micro Nikkor 85mm f/3.5G ED VR"),
        ("A8 38 18 30 34 3C D3 0E", "AF-P DX Nikkor 10-20mm f/4.5-5.6G VR"),
        ("A8 38 18 30 34 3C D3 8E", "AF-P DX Nikkor 10-20mm f/4.5-5.6G VR"),
        ("A8 48 80 98 30 30 AA 0E", "AF-S Zoom-Nikkor 200-400mm f/4G IF-ED VR II"),
        ("A8 48 8E 8E 30 30 C3 0E", "AF-S Nikkor 300mm f/4E PF ED VR"),
        ("A8 48 8E 8E 30 30 C3 4E", "AF-S Nikkor 300mm f/4E PF ED VR"),
        ("A9 48 7C 98 30 30 D4 0E", "AF-S Nikkor 180-400mm f/4E TC1.4 FL ED VR"),
        ("A9 48 7C 98 30 30 D4 4E", "AF-S Nikkor 180-400mm f/4E TC1.4 FL ED VR"),
        ("A9 4C 31 31 14 14 C4 06", "AF-S Nikkor 20mm f/1.8G ED"),
        ("A9 54 80 80 18 18 AB 0E", "AF-S Nikkor 200mm f/2G ED VR II"),
        ("AA 3C 37 6E 30 30 AC 0E", "AF-S Nikkor 24-120mm f/4G ED VR"),
        ("AA 48 37 5C 24 24 C5 0E", "AF-S Nikkor 24-70mm f/2.8E ED VR"),
        ("AA 48 37 5C 24 24 C5 4E", "AF-S Nikkor 24-70mm f/2.8E ED VR"),
        ("AA 48 88 A4 3C 3C D5 0E", "AF-S Nikkor 180-400mm f/4E TC1.4 FL ED VR + 1.4x TC"),
        ("AA 48 88 A4 3C 3C D5 4E", "AF-S Nikkor 180-400mm f/4E TC1.4 FL ED VR + 1.4x TC"),
        ("AB 3C A0 A0 30 30 C6 4E", "AF-S Nikkor 500mm f/4E FL ED VR"),
        ("AB 44 5C 8E 34 3C D6 0E", "AF-P Nikkor 70-300mm f/4.5-5.6E ED VR"),
        ("AB 44 5C 8E 34 3C D6 4E", "AF-P Nikkor 70-300mm f/4.5-5.6E ED VR"),
        ("AB 44 5C 8E 34 3C D6 CE", "AF-P Nikkor 70-300mm f/4.5-5.6E ED VR"),
        ("AC 38 53 8E 34 3C AE 0E", "AF-S DX Nikkor 55-300mm f/4.5-5.6G ED VR"),
        ("AC 3C A6 A6 30 30 C7 4E", "AF-S Nikkor 600mm f/4E FL ED VR"),
        ("AC 54 3C 3C 0C 0C D7 06", "AF-S Nikkor 28mm f/1.4E ED"),
        ("AC 54 3C 3C 0C 0C D7 46", "AF-S Nikkor 28mm f/1.4E ED"),
        ("AD 3C 2D 8E 2C 3C AF 0E", "AF-S DX Nikkor 18-300mm f/3.5-5.6G ED VR"),
        ("AD 3C A0 A0 3C 3C D8 0E", "AF-S Nikkor 500mm f/5.6E PF ED VR"),
        ("AD 3C A0 A0 3C 3C D8 4E", "AF-S Nikkor 500mm f/5.6E PF ED VR"),
        ("AD 48 28 60 24 30 C8 0E", "AF-S DX Nikkor 16-80mm f/2.8-4E ED VR"),
        ("AD 48 28 60 24 30 C8 4E", "AF-S DX Nikkor 16-80mm f/2.8-4E ED VR"),
        ("AE 3C 80 A0 3C 3C C9 0E", "AF-S Nikkor 200-500mm f/5.6E ED VR"),
        ("AE 3C 80 A0 3C 3C C9 4E", "AF-S Nikkor 200-500mm f/5.6E ED VR"),
        ("AE 54 62 62 0C 0C B0 06", "AF-S Nikkor 85mm f/1.4G"),
        ("AF 4C 37 37 14 14 CC 06", "AF-S Nikkor 24mm f/1.8G ED"),
        ("AF 54 44 44 0C 0C B1 06", "AF-S Nikkor 35mm f/1.4G"),
        ("B0 4C 50 50 14 14 B2 06", "AF-S Nikkor 50mm f/1.8G"),
        ("B1 48 48 48 24 24 B3 06", "AF-S DX Micro Nikkor 40mm f/2.8G"),
        ("B2 48 5C 80 30 30 B4 0E", "AF-S Nikkor 70-200mm f/4G ED VR"),
        ("B3 4C 62 62 14 14 B5 06", "AF-S Nikkor 85mm f/1.8G"),
        ("B4 40 37 62 2C 34 B6 0E", "AF-S Zoom-Nikkor 24-85mm f/3.5-4.5G IF-ED VR"),
        ("B5 4C 3C 3C 14 14 B7 06", "AF-S Nikkor 28mm f/1.8G"),
        ("B6 3C B0 B0 3C 3C B8 0E", "AF-S VR Nikkor 800mm f/5.6E FL ED"),
        ("B6 3C B0 B0 3C 3C B8 4E", "AF-S VR Nikkor 800mm f/5.6E FL ED"),
        ("B6 48 37 56 24 24 1C 02", "Sigma 24-60mm F2.8 EX DG"),
        ("B7 44 60 98 34 3C B9 0E", "AF-S Nikkor 80-400mm f/4.5-5.6G ED VR"),
        ("B8 40 2D 44 2C 34 BA 06", "AF-S Nikkor 18-35mm f/3.5-4.5G ED"),
        ("BB 48 5C 80 24 24 4B 4E", "Sigma 70-200mm F2.8 DG OS HSM | S"),
        ("BC 54 3C 3C 0C 0C 4B 46", "Sigma 28mm F1.4 DG HSM | A"),
        ("BD 54 48 48 0C 0C 4B 46", "Sigma 40mm F1.4 DG HSM | A"),
        ("BE 54 6A 6A 0C 0C 4B 46", "Sigma 105mm F1.4 DG HSM | A"),
        ("BF 3C 1B 1B 30 30 01 04", "Irix 11mm f/4 Firefly"),
        ("BF 4E 26 26 1E 1E 01 04", "Irix 15mm f/2.4 Firefly"),
        ("C1 48 24 37 24 24 4B 46", "Sigma 14-24mm F2.8 DG HSM | A"),
        ("C2 4C 24 24 14 14 4B 06", "Sigma 14mm F1.8 DG HSM | A"),
        ("C3 34 68 98 38 40 4B 4E", "Sigma 100-400mm F5-6.3 DG OS HSM | C"),
        ("C4 4C 73 73 14 14 4B 46", "Sigma 135mm F1.8 DG HSM | A"),
        ("C8 54 44 44 0D 0D DF 46", "Tamron SP 35mm f/1.4 Di USD (F045)"),
        ("C8 54 62 62 0C 0C 4B 06", "Sigma 85mm F1.4 DG HSM | A"),
        ("C8 54 62 62 0C 0C 4B 46", "Sigma 85mm F1.4 DG HSM | A"),
        ("C9 3C 44 76 25 31 DF 4E", "Tamron 35-150mm f/2.8-4 Di VC OSD (A043)"),
        ("C9 48 37 5C 24 24 4B 4E", "Sigma 24-70mm F2.8 DG OS HSM | A"),
        ("CA 3C 1F 37 30 30 4B 46", "Sigma 12-24mm F4 DG HSM | A"),
        ("CA 48 27 3E 24 24 DF 4E", "Tamron SP 15-30mm f/2.8 Di VC USD G2 (A041)"),
        ("CB 3C 2B 44 24 31 DF 46", "Tamron 17-35mm f/2.8-4 Di OSD (A037)"),
        ("CC 44 68 98 34 41 DF 0E", "Tamron 100-400mm f/4.5-6.3 Di VC USD"),
        ("CC 4C 50 68 14 14 4B 06", "Sigma 50-100mm F1.8 DC HSM | A"),
        ("CD 3D 2D 70 2E 3C 4B 0E", "Sigma 18-125mm F3.8-5.6 DC OS HSM"),
        ("CE 00 37 5C 25 25 DF 4E", "Tamron SP 24-70mm f/2.8 Di VC USD G2 (A032)"),
        ("CE 34 76 A0 38 40 4B 0E", "Sigma 150-500mm F5-6.3 DG OS APO HSM"),
        ("CE 47 37 5C 25 25 DF 4E", "Tamron SP 24-70mm f/2.8 Di VC USD G2 (A032)"),
        ("CF 38 6E 98 34 3C 4B 0E", "Sigma APO 120-400mm F4.5-5.6 DG OS HSM"),
        ("CF 47 5C 8E 31 3D DF 0E", "Tamron SP 70-300mm f/4-5.6 Di VC USD (A030)"),
        ("D2 3C 8E B0 3C 3C 4B 02", "Sigma APO 300-800mm F5.6 EX DG HSM"),
        ("DB 40 11 11 2C 2C 1C 06", "Sigma 8mm F3.5 EX DG Circular Fisheye"),
        ("DC 48 19 19 24 24 4B 06", "Sigma 10mm F2.8 EX DC HSM Fisheye"),
        ("DE 54 50 50 0C 0C 4B 06", "Sigma 50mm F1.4 EX DG HSM"),
        ("E0 3C 5C 8E 30 3C 4B 06", "Sigma 70-300mm F4-5.6 APO DG Macro HSM"),
        ("E0 40 2D 98 2C 41 DF 0E", "Tamron 18-400mm f/3.5-6.3 Di II VC HLD (B028)"),
        ("E0 40 2D 98 2C 41 DF 4E", "Tamron 18-400mm f/3.5-6.3 Di II VC HLD (B028)"),
        ("E1 40 19 36 2C 35 DF 0E", "Tamron 10-24mm f/3.5-4.5 Di II VC HLD (B023)"),
        ("E1 40 19 36 2C 35 DF 4E", "Tamron 10-24mm f/3.5-4.5 Di II VC HLD (B023)"),
        ("E1 58 37 37 14 14 1C 02", "Sigma 24mm F1.8 EX DG Aspherical Macro"),
        ("E2 47 5C 80 24 24 DF 4E", "Tamron SP 70-200mm f/2.8 Di VC USD G2 (A025)"),
        ("E3 40 76 A6 38 40 DF 0E", "Tamron SP 150-600mm f/5-6.3 Di VC USD G2 (A022)"),
        ("E3 40 76 A6 38 40 DF 4E", "Tamron SP 150-600mm f/5-6.3 Di VC USD G2"),
        ("E3 54 50 50 24 24 35 02", "Sigma Macro 50mm F2.8 EX DG"),
        ("E4 54 64 64 24 24 DF 0E", "Tamron SP 90mm f/2.8 Di VC USD Macro 1:1 (F017)"),
        ("E5 4C 62 62 14 14 C9 4E", "Tamron SP 85mm f/1.8 Di VC USD (F016)"),
        ("E5 54 6A 6A 24 24 35 02", "Sigma Macro 105mm F2.8 EX DG"),
        ("E6 40 2D 80 2C 40 DF 0E", "Tamron 18-200mm f/3.5-6.3 Di II VC (B018)"),
        ("E6 41 3C 8E 2C 40 1C 02", "Sigma 28-300mm F3.5-6.3 DG Macro"),
        ("E7 4C 4C 4C 14 14 DF 0E", "Tamron SP 45mm f/1.8 Di VC USD (F013)"),
        ("E8 4C 44 44 14 14 DF 0E", "Tamron SP 35mm f/1.8 Di VC USD (F012)"),
        ("E9 48 27 3E 24 24 DF 0E", "Tamron SP 15-30mm f/2.8 Di VC USD (A012)"),
        ("E9 54 37 5C 24 24 1C 02", "Sigma 24-70mm F2.8 EX DG Macro"),
        ("EA 40 29 8E 2C 40 DF 0E", "Tamron 16-300mm f/3.5-6.3 Di II VC PZD (B016)"),
        ("EA 48 27 27 24 24 1C 02", "Sigma 15mm F2.8 EX Diagonal Fisheye"),
        ("EB 40 76 A6 38 40 DF 0E", "Tamron SP AF 150-600mm f/5-6.3 VC USD (A011)"),
        ("EC 3E 3C 8E 2C 40 DF 0E", "Tamron 28-300mm f/3.5-6.3 Di VC PZD A010"),
        ("ED 40 2D 80 2C 40 4B 0E", "Sigma 18-200mm F3.5-6.3 DC OS HSM"),
        ("EE 48 5C 80 24 24 4B 06", "Sigma 70-200mm F2.8 EX APO DG Macro HSM II"),
        ("F0 38 1F 37 34 3C 4B 06", "Sigma 12-24mm F4.5-5.6 EX DG Aspherical HSM"),
        ("F0 3F 2D 8A 2C 40 DF 0E", "Tamron AF 18-270mm f/3.5-6.3 Di II VC PZD (B008)"),
        ("F1 44 A0 A0 34 34 4B 02", "Sigma APO 500mm F4.5 EX DG HSM"),
        ("F1 47 5C 8E 30 3C DF 0E", "Tamron SP 70-300mm f/4-5.6 Di VC USD (A005)"),
        ("F3 48 68 8E 30 30 4B 02", "Sigma APO 100-300mm F4 EX IF HSM"),
        ("F3 54 2B 50 24 24 84 0E", "Tamron SP AF 17-50mm f/2.8 XR Di II VC LD Aspherical (IF) (B005)"),
        ("F4 4C 7C 7C 2C 2C 4B 02", "Sigma APO Macro 180mm F3.5 EX DG HSM"),
        ("F4 54 56 56 18 18 84 06", "Tamron SP AF 60mm f/2.0 Di II Macro 1:1 (G005)"),
        ("F5 40 2C 8A 2C 40 40 0E", "Tamron AF 18-270mm f/3.5-6.3 Di II VC LD Aspherical (IF) Macro (B003)"),
        ("F5 48 76 76 24 24 4B 06", "Sigma APO Macro 150mm F2.8 EX DG HSM"),
        ("F5 48 76 76 24 24 F1 06", "Sigma APO Macro 150mm F2.8 EX DG HSM + 1.4x TC"),
        ("F6 3F 18 37 2C 34 84 06", "Tamron SP AF 10-24mm f/3.5-4.5 Di II LD Aspherical (IF) (B001)"),
        ("F6 3F 18 37 2C 34 DF 06", "Tamron SP AF 10-24mm f/3.5-4.5 Di II LD Aspherical (IF) (B001)"),
        ("F6 48 2D 50 24 24 4B 06", "Sigma 18-50mm F2.8 EX DC Macro"),
        ("F7 53 5C 80 24 24 40 06", "Tamron SP AF 70-200mm f/2.8 Di LD (IF) Macro (A001)"),
        ("F7 53 5C 80 24 24 84 06", "Tamron SP AF 70-200mm f/2.8 Di LD (IF) Macro (A001)"),
        ("F8 54 3E 3E 0C 0C 4B 06", "Sigma 30mm F1.4 EX DC HSM"),
        ("F8 54 64 64 24 24 DF 06", "Tamron SP AF 90mm f/2.8 Di Macro 1:1 (272NII)"),
        ("F8 55 64 64 24 24 84 06", "Tamron SP AF 90mm f/2.8 Di Macro 1:1 (272NII)"),
        ("F9 3C 19 31 30 3C 4B 06", "Sigma 10-20mm F4-5.6 EX DC HSM"),
        ("F9 40 3C 8E 2C 40 40 0E", "Tamron AF 28-300mm f/3.5-6.3 XR Di VC LD Aspherical (IF) Macro (A20)"),
        ("FA 54 3C 5E 24 24 84 06", "Tamron SP AF 28-75mm f/2.8 XR Di LD Aspherical (IF) Macro (A09NII)"),
        ("FA 54 3C 5E 24 24 DF 06", "Tamron SP AF 28-75mm f/2.8 XR Di LD Aspherical (IF) Macro (A09NII)"),
        ("FA 54 6E 8E 24 24 4B 02", "Sigma APO 120-300mm F2.8 EX DG HSM"),
        ("FB 54 2B 50 24 24 84 06", "Tamron SP AF 17-50mm f/2.8 XR Di II LD Aspherical (IF) (A16NII)"),
        ("FB 54 8E 8E 24 24 4B 02", "Sigma APO 300mm F2.8 EX DG HSM"),
        ("FC 40 2D 80 2C 40 DF 06", "Tamron AF 18-200mm f/3.5-6.3 XR Di II LD Aspherical (IF) Macro (A14NII)"),
        ("FD 00 3C 3C 18 18 DF 00", "Voigtlander APO-Lanthar 28mm F2 Aspherical"),
        ("FD 00 44 44 18 18 DF 00", "Voigtlander APO-Lanthar 35mm F2"),
        ("FD 00 48 48 07 07 DF 00", "Voigtlander Nokton 40mm F1.2 Aspherical"),
        ("FD 00 50 50 18 18 DF 00", "Voigtlander APO-Lanthar 50mm F2 Aspherical"),
        ("FD 00 59 59 18 18 DF 00", "Voigtlander Macro APO-Lanthar 65mm F2"),
        ("FD 47 50 76 24 24 4B 06", "Sigma 50-150mm F2.8 EX APO DC HSM II"),
        ("FE 47 00 00 24 24 4B 06", "Sigma 4.5mm F2.8 EX DC HSM Circular Fisheye"),
        ("FE 48 37 5C 24 24 DF 0E", "Tamron SP 24-70mm f/2.8 Di VC USD (A007)"),
        ("FE 53 5C 80 24 24 84 06", "Tamron SP AF 70-200mm f/2.8 Di LD (IF) Macro (A001)"),
        ("FE 54 5C 80 24 24 DF 0E", "Tamron SP 70-200mm f/2.8 Di VC USD (A009)"),
        ("FE 54 64 64 24 24 DF 0E", "Tamron SP 90mm f/2.8 Di VC USD Macro 1:1 (F004)"),
        ("FF 40 2D 80 2C 40 4B 06", "Sigma 18-200mm F3.5-6.3 DC"),
    ],
    other: Some(lens_id_conv),
    ..Lookup::EMPTY
};

/// AF points for AFInfo models with 11 focus points.
pub static AF_POINTS11: Lookup = Lookup {
    numbers: &[(0, "(none)"), (2047, "All 11 Points")],
    bits: Some(&[
        (0, "Center"),
        (1, "Top"),
        (2, "Bottom"),
        (3, "Mid-left"),
        (4, "Mid-right"),
        (5, "Upper-left"),
        (6, "Upper-right"),
        (7, "Lower-left"),
        (8, "Lower-right"),
        (9, "Far Left"),
        (10, "Far Right"),
    ]),
    ..Lookup::EMPTY
};

/// Nikon AF information.
pub static AF_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "AFAreaMode", &[PrintMap(&[
            (0, "Single Area"),
            (1, "Dynamic Area"),
            (2, "Dynamic Area (closest subject)"),
            (3, "Group Dynamic"),
            (4, "Single Area (wide)"),
            (5, "Dynamic Area (wide)"),
        ])]),
        tag(1, "AFPoint", &[PrintMap(&[
            (0, "Center"),
            (1, "Top"),
            (2, "Bottom"),
            (3, "Mid-left"),
            (4, "Mid-right"),
            (5, "Upper-left"),
            (6, "Upper-right"),
            (7, "Lower-left"),
            (8, "Lower-right"),
            (9, "Far Left"),
            (10, "Far Right"),
        ])]),
        tag(2, "AFPointsInFocus", &[Format("int16u"), PrintLookup(&AF_POINTS11)]),
    ],
    ..TableDef::binary_rw("Nikon::AFInfo")
};

pub static AF_DETECTION_METHOD: Names = &[(0, "Phase Detect"), (1, "Contrast Detect"), (2, "Hybrid")];

pub static AF_AREA_MODE_PD: Names = &[
    (0, "Single Area"),
    (1, "Dynamic Area"),
    (2, "Dynamic Area (closest subject)"),
    (3, "Group Dynamic"),
    (4, "Dynamic Area (9 points)"),
    (5, "Dynamic Area (21 points)"),
    (6, "Dynamic Area (51 points)"),
    (7, "Dynamic Area (51 points, 3D-tracking)"),
    (8, "Auto-area"),
    (9, "Dynamic Area (3D-tracking)"),
    (10, "Single Area (wide)"),
    (11, "Dynamic Area (wide)"),
    (12, "Dynamic Area (wide, 3D-tracking)"),
    (13, "Group Area"),
    (14, "Dynamic Area (25 points)"),
    (15, "Dynamic Area (72 points)"),
    (16, "Group Area (HL)"),
    (17, "Group Area (VL)"),
    (18, "Dynamic Area (49 points)"),
    (128, "Single"),
    (129, "Auto (41 points)"),
    (130, "Subject Tracking (41 points)"),
    (131, "Face Priority (41 points)"),
    (192, "Pinpoint"),
    (193, "Single"),
    (194, "Dynamic"),
    (195, "Wide (S)"),
    (196, "Wide (L)"),
    (197, "Auto"),
    (199, "Auto"),
];

pub static AF_AREA_MODE_CD: Names = &[
    (0, "Contrast-detect"),
    (1, "Contrast-detect (normal area)"),
    (2, "Contrast-detect (wide area)"),
    (3, "Contrast-detect (face priority)"),
    (4, "Contrast-detect (subject tracking)"),
    (128, "Single"),
    (129, "Auto (41 points)"),
    (130, "Subject Tracking (41 points)"),
    (131, "Face Priority (41 points)"),
    (192, "Pinpoint"),
    (193, "Single"),
    (194, "Dynamic"),
    (195, "Wide (S)"),
    (196, "Wide (L)"),
    (197, "Auto"),
    (198, "Auto (People)"),
    (199, "Auto (Animal)"),
    (200, "Normal-area AF"),
    (201, "Wide-area AF"),
    (202, "Face-priority AF"),
    (203, "Subject-tracking AF"),
    (204, "Dynamic Area (S)"),
    (205, "Dynamic Area (M)"),
    (206, "Dynamic Area (L)"),
    (207, "3D-tracking"),
    (208, "Wide-Area (C1/C2)"),
];

pub static AF_INFO2_V0100: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0), id(4), id(6)],
    tags: &[
        tag(0, "AFInfo2Version", &[Format("undef[4]"), NotWritable, RawConv(|v, cx| cx.keep("AFInfo2Version", v))]),
        tag(4, "AFDetectionMethod", &[
            RawConv(|v, cx| cx.keep("AFDetectionMethod", v)),
            PrintMap(AF_DETECTION_METHOD),
        ]),
        choice(id(5), &[
            info("AFAreaMode", &[Condition(|cx| cx.get("AFDetectionMethod") == 0), PrintMap(AF_AREA_MODE_PD)]),
            info("AFAreaMode", &[PrintMap(AF_AREA_MODE_CD)]),
        ]),
        tag(6, "FocusPointSchema", &[
            RawConv(|v, cx| cx.keep("FocusPointSchema", v)),
            PrintMap(&[(0, "Off"), (1, "51-point"), (2, "11-point"), (3, "39-point")]),
        ]),
        choice(id(7), &[
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 1),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "C6 (Center)"),
                    (2, "B6"),
                    (3, "A5"),
                    (4, "D6"),
                    (5, "E5"),
                    (6, "C7"),
                    (7, "B7"),
                    (8, "A6"),
                    (9, "D7"),
                    (10, "E6"),
                    (11, "C5"),
                    (12, "B5"),
                    (13, "A4"),
                    (14, "D5"),
                    (15, "E4"),
                    (16, "C8"),
                    (17, "B8"),
                    (18, "A7"),
                    (19, "D8"),
                    (20, "E7"),
                    (21, "C9"),
                    (22, "B9"),
                    (23, "A8"),
                    (24, "D9"),
                    (25, "E8"),
                    (26, "C10"),
                    (27, "B10"),
                    (28, "A9"),
                    (29, "D10"),
                    (30, "E9"),
                    (31, "C11"),
                    (32, "B11"),
                    (33, "D11"),
                    (34, "C4"),
                    (35, "B4"),
                    (36, "A3"),
                    (37, "D4"),
                    (38, "E3"),
                    (39, "C3"),
                    (40, "B3"),
                    (41, "A2"),
                    (42, "D3"),
                    (43, "E2"),
                    (44, "C2"),
                    (45, "B2"),
                    (46, "A1"),
                    (47, "D2"),
                    (48, "E1"),
                    (49, "C1"),
                    (50, "B1"),
                    (51, "D1"),
                ]),
            ]),
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 2),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "Center"),
                    (2, "Top"),
                    (3, "Bottom"),
                    (4, "Mid-left"),
                    (5, "Upper-left"),
                    (6, "Lower-left"),
                    (7, "Far Left"),
                    (8, "Mid-right"),
                    (9, "Upper-right"),
                    (10, "Lower-right"),
                    (11, "Far Right"),
                ]),
            ]),
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 3),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "C6 (Center)"),
                    (2, "B6"),
                    (3, "A2"),
                    (4, "D6"),
                    (5, "E2"),
                    (6, "C7"),
                    (7, "B7"),
                    (8, "A3"),
                    (9, "D7"),
                    (10, "E3"),
                    (11, "C5"),
                    (12, "B5"),
                    (13, "A1"),
                    (14, "D5"),
                    (15, "E1"),
                    (16, "C8"),
                    (17, "B8"),
                    (18, "D8"),
                    (19, "C9"),
                    (20, "B9"),
                    (21, "D9"),
                    (22, "C10"),
                    (23, "B10"),
                    (24, "D10"),
                    (25, "C11"),
                    (26, "B11"),
                    (27, "D11"),
                    (28, "C4"),
                    (29, "B4"),
                    (30, "D4"),
                    (31, "C3"),
                    (32, "B3"),
                    (33, "D3"),
                    (34, "C2"),
                    (35, "B2"),
                    (36, "D2"),
                    (37, "C1"),
                    (38, "B1"),
                    (39, "D1"),
                ]),
            ]),
            info("PrimaryAFPoint", &[Condition(|cx| cx.get("FocusPointSchema") == 0), PrintMap(&[(0, "(none)")])]),
        ]),
        choice(id(8), &[
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 1),
                Format("undef[7]"),
                ValueConv(|v, _| unpack(repeat("H2", 7), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS51)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS51)),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 2),
                Format("undef[2]"),
                ValueConv(|v, _| unpack1("v", v)),
                ValueConvInv(|v, _| pack!("v", v)),
                PrintLookup(&Lookup {
                    numbers: &[(0, "(none)"), (2047, "All 11 Points")],
                    bits: Some(&[
                        (0, "Center"),
                        (1, "Top"),
                        (2, "Bottom"),
                        (3, "Mid-left"),
                        (4, "Upper-left"),
                        (5, "Lower-left"),
                        (6, "Far Left"),
                        (7, "Mid-right"),
                        (8, "Upper-right"),
                        (9, "Lower-right"),
                        (10, "Far Right"),
                    ]),
                    ..Lookup::EMPTY
                }),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 3),
                Format("undef[5]"),
                ValueConv(|v, _| unpack(repeat("H2", 5), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS39)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS39)),
            ]),
            info("AFPointsUsed", &[Condition(|cx| cx.get("FocusPointSchema") == 0), PrintMap(&[(0, "(none)")])]),
        ]),
        tag(16, "AFImageWidth", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(18, "AFImageHeight", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(20, "AFAreaXPosition", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(22, "AFAreaYPosition", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(24, "AFAreaWidth", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(26, "AFAreaHeight", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        choice(id(28), &[
            info("ContrastDetectAFInFocus", &[
                Condition(|cx| cx.get("AFDetectionMethod") == 1),
                PrintMap(&[(0, "No"), (1, "Yes")]),
            ]),
            info("AFPointsSelected", &[
                Condition(|cx| cx.get("FocusPointSchema") == 7),
                Format("undef[20]"),
                ValueConv(|v, _| unpack(repeat("H2", 20), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS153)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS153)),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::AFInfo2V0100")
};

pub static AF_INFO2_V0101: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0), id(4), id(5), id(6)],
    tags: &[
        tag(0, "AFInfo2Version", &[Format("undef[4]"), NotWritable, RawConv(|v, cx| cx.keep("AFInfo2Version", v))]),
        tag(4, "AFDetectionMethod", &[
            RawConv(|v, cx| cx.keep("AFDetectionMethod", v)),
            PrintMap(AF_DETECTION_METHOD),
        ]),
        choice(id(5), &[
            info("AFAreaMode", &[
                Condition(|cx| cx.get("AFDetectionMethod") == 0),
                RawConv(|v, cx| cx.keep("AFAreaMode", v)),
                PrintMap(AF_AREA_MODE_PD),
            ]),
            info("AFAreaMode", &[RawConv(|v, cx| cx.keep("AFAreaMode", v)), PrintMap(AF_AREA_MODE_CD)]),
        ]),
        tag(6, "FocusPointSchema", &[
            RawConv(|v, cx| cx.keep("FocusPointSchema", v)),
            PrintMap(&[(0, "Off"), (1, "51-point"), (2, "11-point"), (7, "153-point")]),
        ]),
        choice(id(8), &[
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 1),
                Format("undef[7]"),
                ValueConv(|v, _| unpack(repeat("H2", 7), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS51)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS51)),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 2),
                Format("undef[2]"),
                ValueConv(|v, _| unpack1("v", v)),
                ValueConvInv(|v, _| pack!("v", v)),
                PrintLookup(&Lookup {
                    numbers: &[(0, "(none)"), (2047, "All 11 Points")],
                    bits: Some(&[
                        (0, "Center"),
                        (1, "Top"),
                        (2, "Bottom"),
                        (3, "Mid-left"),
                        (4, "Upper-left"),
                        (5, "Lower-left"),
                        (6, "Far Left"),
                        (7, "Mid-right"),
                        (8, "Upper-right"),
                        (9, "Lower-right"),
                        (10, "Far Right"),
                    ]),
                    ..Lookup::EMPTY
                }),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 7),
                Format("undef[20]"),
                ValueConv(|v, _| unpack(repeat("H2", 20), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS153)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS153)),
            ]),
            info("AFPointsUsed", &[Condition(|cx| cx.get("FocusPointSchema") == 0), PrintMap(&[(0, "(none)")])]),
        ]),
        choice(id(28), &[
            info("ContrastDetectAFInFocus", &[
                Condition(|cx| cx.get("AFDetectionMethod") == 1),
                PrintMap(&[(0, "No"), (1, "Yes")]),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| {
                    cx.get("FocusPointSchema") == 1
                        && (cx.get("AFAreaMode") == 8 || cx.get("AFAreaMode") == 9 || cx.get("AFAreaMode") == 13)
                }),
                Format("undef[7]"),
                ValueConv(|v, _| unpack(repeat("H2", 7), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS51)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS51)),
            ]),
            info("AFPointsSelected", &[
                Condition(|cx| {
                    cx.get("FocusPointSchema") == 7
                        && (cx.get("AFAreaMode") == 8 || cx.get("AFAreaMode") == 9 || cx.get("AFAreaMode") == 13)
                }),
                Format("undef[20]"),
                ValueConv(|v, _| unpack(repeat("H2", 20), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS153)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS153)),
            ]),
        ]),
        choice(id(48), &[
            info("AFPointsInFocus", &[
                Condition(|cx| cx.get("FocusPointSchema") == 1),
                Format("undef[7]"),
                ValueConv(|v, _| unpack(repeat("H2", 7), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS51)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS51)),
            ]),
            info("AFPointsInFocus", &[
                Condition(|cx| cx.get("FocusPointSchema") == 7),
                Format("undef[20]"),
                ValueConv(|v, _| unpack(repeat("H2", 20), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS153)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS153)),
            ]),
        ]),
        choice(id(68), &[
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 1),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "C6 (Center)"),
                    (2, "B6"),
                    (3, "A5"),
                    (4, "D6"),
                    (5, "E5"),
                    (6, "C7"),
                    (7, "B7"),
                    (8, "A6"),
                    (9, "D7"),
                    (10, "E6"),
                    (11, "C5"),
                    (12, "B5"),
                    (13, "A4"),
                    (14, "D5"),
                    (15, "E4"),
                    (16, "C8"),
                    (17, "B8"),
                    (18, "A7"),
                    (19, "D8"),
                    (20, "E7"),
                    (21, "C9"),
                    (22, "B9"),
                    (23, "A8"),
                    (24, "D9"),
                    (25, "E8"),
                    (26, "C10"),
                    (27, "B10"),
                    (28, "A9"),
                    (29, "D10"),
                    (30, "E9"),
                    (31, "C11"),
                    (32, "B11"),
                    (33, "D11"),
                    (34, "C4"),
                    (35, "B4"),
                    (36, "A3"),
                    (37, "D4"),
                    (38, "E3"),
                    (39, "C3"),
                    (40, "B3"),
                    (41, "A2"),
                    (42, "D3"),
                    (43, "E2"),
                    (44, "C2"),
                    (45, "B2"),
                    (46, "A1"),
                    (47, "D2"),
                    (48, "E1"),
                    (49, "C1"),
                    (50, "B1"),
                    (51, "D1"),
                ]),
            ]),
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 2),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "Center"),
                    (2, "Top"),
                    (3, "Bottom"),
                    (4, "Mid-left"),
                    (5, "Upper-left"),
                    (6, "Lower-left"),
                    (7, "Far Left"),
                    (8, "Mid-right"),
                    (9, "Upper-right"),
                    (10, "Lower-right"),
                    (11, "Far Right"),
                ]),
            ]),
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 7),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "E9 (Center)"),
                    (2, "D9"),
                    (3, "C9"),
                    (4, "B9"),
                    (5, "A9"),
                    (6, "F9"),
                    (7, "G9"),
                    (8, "H9"),
                    (9, "I9"),
                    (10, "E10"),
                    (11, "D10"),
                    (12, "C10"),
                    (13, "B10"),
                    (14, "A10"),
                    (15, "F10"),
                    (16, "G10"),
                    (17, "H10"),
                    (18, "I10"),
                    (19, "E11"),
                    (20, "D11"),
                    (21, "C11"),
                    (22, "B11"),
                    (23, "A11"),
                    (24, "F11"),
                    (25, "G11"),
                    (26, "H11"),
                    (27, "I11"),
                    (28, "E8"),
                    (29, "D8"),
                    (30, "C8"),
                    (31, "B8"),
                    (32, "A8"),
                    (33, "F8"),
                    (34, "G8"),
                    (35, "H8"),
                    (36, "I8"),
                    (37, "E7"),
                    (38, "D7"),
                    (39, "C7"),
                    (40, "B7"),
                    (41, "A7"),
                    (42, "F7"),
                    (43, "G7"),
                    (44, "H7"),
                    (45, "I7"),
                    (46, "E12"),
                    (47, "D12"),
                    (48, "C12"),
                    (49, "B12"),
                    (50, "A12"),
                    (51, "F12"),
                    (52, "G12"),
                    (53, "H12"),
                    (54, "I12"),
                    (55, "E13"),
                    (56, "D13"),
                    (57, "C13"),
                    (58, "B13"),
                    (59, "A13"),
                    (60, "F13"),
                    (61, "G13"),
                    (62, "H13"),
                    (63, "I13"),
                    (64, "E14"),
                    (65, "D14"),
                    (66, "C14"),
                    (67, "B14"),
                    (68, "A14"),
                    (69, "F14"),
                    (70, "G14"),
                    (71, "H14"),
                    (72, "I14"),
                    (73, "E15"),
                    (74, "D15"),
                    (75, "C15"),
                    (76, "B15"),
                    (77, "A15"),
                    (78, "F15"),
                    (79, "G15"),
                    (80, "H15"),
                    (81, "I15"),
                    (82, "E16"),
                    (83, "D16"),
                    (84, "C16"),
                    (85, "B16"),
                    (86, "A16"),
                    (87, "F16"),
                    (88, "G16"),
                    (89, "H16"),
                    (90, "I16"),
                    (91, "E17"),
                    (92, "D17"),
                    (93, "C17"),
                    (94, "B17"),
                    (95, "A17"),
                    (96, "F17"),
                    (97, "G17"),
                    (98, "H17"),
                    (99, "I17"),
                    (100, "E6"),
                    (101, "D6"),
                    (102, "C6"),
                    (103, "B6"),
                    (104, "A6"),
                    (105, "F6"),
                    (106, "G6"),
                    (107, "H6"),
                    (108, "I6"),
                    (109, "E5"),
                    (110, "D5"),
                    (111, "C5"),
                    (112, "B5"),
                    (113, "A5"),
                    (114, "F5"),
                    (115, "G5"),
                    (116, "H5"),
                    (117, "I5"),
                    (118, "E4"),
                    (119, "D4"),
                    (120, "C4"),
                    (121, "B4"),
                    (122, "A4"),
                    (123, "F4"),
                    (124, "G4"),
                    (125, "H4"),
                    (126, "I4"),
                    (127, "E3"),
                    (128, "D3"),
                    (129, "C3"),
                    (130, "B3"),
                    (131, "A3"),
                    (132, "F3"),
                    (133, "G3"),
                    (134, "H3"),
                    (135, "I3"),
                    (136, "E2"),
                    (137, "D2"),
                    (138, "C2"),
                    (139, "B2"),
                    (140, "A2"),
                    (141, "F2"),
                    (142, "G2"),
                    (143, "H2"),
                    (144, "I2"),
                    (145, "E1"),
                    (146, "D1"),
                    (147, "C1"),
                    (148, "B1"),
                    (149, "A1"),
                    (150, "F1"),
                    (151, "G1"),
                    (152, "H1"),
                    (153, "I1"),
                ]),
            ]),
            info("PrimaryAFPoint", &[Condition(|cx| cx.get("FocusPointSchema") == 0), PrintMap(&[(0, "(none)")])]),
        ]),
        tag(70, "AFImageWidth", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(72, "AFImageHeight", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(74, "AFAreaXPosition", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(76, "AFAreaYPosition", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(78, "AFAreaWidth", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(80, "AFAreaHeight", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(82, "ContrastDetectAFInFocus", &[
            Condition(|cx| cx.get("AFDetectionMethod") == 1),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::AFInfo2V0101")
};

pub static AF_INFO2_V0200: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0), id(6)],
    tags: &[
        tag(0, "AFInfo2Version", &[Format("undef[4]"), NotWritable, RawConv(|v, cx| cx.keep("AFInfo2Version", v))]),
        tag(5, "AFAreaMode", &[PrintMap(&[
            (128, "Single"),
            (129, "Auto (41 points)"),
            (130, "Subject Tracking (41 points)"),
            (131, "Face Priority (41 points)"),
        ])]),
        tag(6, "PhaseDetectAF", &[
            RawConv(|v, cx| cx.keep("PhaseDetectAF", v)),
            PrintMap(&[(4, "On (73-point)"), (5, "On (5)"), (6, "On (105-point)")]),
        ]),
        choice(id(7), &[
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("PhaseDetectAF") == 4),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "E8 (Center)"),
                    (2, "D8"),
                    (3, "C8"),
                    (4, "B8"),
                    (5, "A8"),
                    (6, "F8"),
                    (7, "G8"),
                    (8, "H8"),
                    (9, "I8"),
                    (10, "E9"),
                    (11, "D9"),
                    (12, "C9"),
                    (13, "B9"),
                    (14, "A9"),
                    (15, "F9"),
                    (16, "G9"),
                    (17, "H9"),
                    (18, "I9"),
                    (19, "E7"),
                    (20, "D7"),
                    (21, "C7"),
                    (22, "B7"),
                    (23, "A7"),
                    (24, "F7"),
                    (25, "G7"),
                    (26, "H7"),
                    (27, "I7"),
                    (28, "E10"),
                    (29, "D10"),
                    (30, "C10"),
                    (31, "B10"),
                    (32, "A10"),
                    (33, "F10"),
                    (34, "G10"),
                    (35, "H10"),
                    (36, "I10"),
                    (37, "E11"),
                    (38, "D11"),
                    (39, "C11"),
                    (40, "B11"),
                    (41, "A11"),
                    (42, "F11"),
                    (43, "G11"),
                    (44, "H11"),
                    (45, "I11"),
                    (46, "E12"),
                    (47, "D12"),
                    (48, "C12"),
                    (49, "B12"),
                    (50, "A12"),
                    (51, "F12"),
                    (52, "G12"),
                    (53, "H12"),
                    (54, "I12"),
                    (55, "E13"),
                    (56, "D13"),
                    (57, "C13"),
                    (58, "B13"),
                    (59, "A13"),
                    (60, "F13"),
                    (61, "G13"),
                    (62, "H13"),
                    (63, "I13"),
                    (64, "E14"),
                    (65, "D14"),
                    (66, "C14"),
                    (67, "B14"),
                    (68, "A14"),
                    (69, "F14"),
                    (70, "G14"),
                    (71, "H14"),
                    (72, "I14"),
                    (73, "E15"),
                    (74, "D15"),
                    (75, "C15"),
                    (76, "B15"),
                    (77, "A15"),
                    (78, "F15"),
                    (79, "G15"),
                    (80, "H15"),
                    (81, "I15"),
                    (82, "E6"),
                    (83, "D6"),
                    (84, "C6"),
                    (85, "B6"),
                    (86, "A6"),
                    (87, "F6"),
                    (88, "G6"),
                    (89, "H6"),
                    (90, "I6"),
                    (91, "E5"),
                    (92, "D5"),
                    (93, "C5"),
                    (94, "B5"),
                    (95, "A5"),
                    (96, "F5"),
                    (97, "G5"),
                    (98, "H5"),
                    (99, "I5"),
                    (100, "E4"),
                    (101, "D4"),
                    (102, "C4"),
                    (103, "B4"),
                    (104, "A4"),
                    (105, "F4"),
                    (106, "G4"),
                    (107, "H4"),
                    (108, "I4"),
                    (109, "E3"),
                    (110, "D3"),
                    (111, "C3"),
                    (112, "B3"),
                    (113, "A3"),
                    (114, "F3"),
                    (115, "G3"),
                    (116, "H3"),
                    (117, "I3"),
                    (118, "E2"),
                    (119, "D2"),
                    (120, "C2"),
                    (121, "B2"),
                    (122, "A2"),
                    (123, "F2"),
                    (124, "G2"),
                    (125, "H2"),
                    (126, "I2"),
                    (127, "E1"),
                    (128, "D1"),
                    (129, "C1"),
                    (130, "B1"),
                    (131, "A1"),
                    (132, "F1"),
                    (133, "G1"),
                    (134, "H1"),
                    (135, "I1"),
                ]),
            ]),
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("PhaseDetectAF") == 5),
                PrintLookup(&Lookup {
                    numbers: &[(0, "(none)"), (82, "F8 (Center)")],
                    other: Some(|v, inverse, _| if inverse { af_point_number(v, 15) } else { af_point_name(v, 15) }),
                    ..Lookup::EMPTY
                }),
            ]),
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("PhaseDetectAF") == 6),
                PrintLookup(&Lookup {
                    numbers: &[(0, "(none)"), (115, "F11 (Center)")],
                    other: Some(|v, inverse, _| if inverse { af_point_number(v, 21) } else { af_point_name(v, 21) }),
                    ..Lookup::EMPTY
                }),
            ]),
        ]),
        choice(id(8), &[
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("PhaseDetectAF") == 4),
                Format("undef[17]"),
                ValueConv(|v, _| unpack(repeat("H2", 17), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS135)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS135)),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("PhaseDetectAF") == 5),
                Format("undef[21]"),
                ValueConv(|v, _| unpack(repeat("H2", 21), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points_grid(v, 15)),
                PrintConvInv(|v, _| print_af_points_grid_inv(v, 15, 21)),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("PhaseDetectAF") == 6),
                Format("undef[29]"),
                ValueConv(|v, _| unpack(repeat("H2", 29), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points_grid(v, 21)),
                PrintConvInv(|v, _| print_af_points_grid_inv(v, 21, 29)),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::AFInfo2V0200")
};

pub static NO_YES: Names = &[(0, "No"), (1, "Yes")];

pub static AF_INFO2_V0300: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0), id(4), id(6), id(7), id(46), id(48)],
    tags: &[
        tag(0, "AFInfo2Version", &[Format("undef[4]"), NotWritable, RawConv(|v, cx| cx.keep("AFInfo2Version", v))]),
        tag(4, "AFDetectionMethod", &[
            RawConv(|v, cx| cx.keep("AFDetectionMethod", v)),
            PrintMap(AF_DETECTION_METHOD),
        ]),
        choice(id(5), &[
            info("AFAreaMode", &[Condition(|cx| cx.get("AFDetectionMethod") == 0), PrintMap(AF_AREA_MODE_PD)]),
            info("AFAreaMode", &[PrintMap(AF_AREA_MODE_CD)]),
        ]),
        tag(6, "FocusPointSchema", &[
            RawConv(|v, cx| cx.keep("FocusPointSchema", v)),
            PrintMap(&[(0, "Off"), (1, "51-point"), (8, "81-point"), (9, "105-point")]),
        ]),
        tag(7, "AFCoordinatesAvailable", &[RawConv(|v, cx| cx.keep("AFCoordinatesAvailable", v)), PrintMap(NO_YES)]),
        choice(id(10), &[
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 1 && cx.get("AFCoordinatesAvailable") == 0),
                Format("undef[7]"),
                ValueConv(|v, _| unpack(repeat("H2", 7), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS51)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS51)),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 8 && cx.get("AFCoordinatesAvailable") == 0),
                Format("undef[11]"),
                ValueConv(|v, _| unpack(repeat("H2", 11), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS81)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS81)),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| cx.get("FocusPointSchema") == 9 && cx.get("AFCoordinatesAvailable") == 0),
                Format("undef[14]"),
                ValueConv(|v, _| unpack(repeat("H2", 14), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS105)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS105)),
            ]),
        ]),
        tag(42, "AFImageWidth", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(44, "AFImageHeight", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(46, "AFAreaXPosition", &[
            Condition(|cx| cx.get("AFCoordinatesAvailable") == 1),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("AFAreaXPosition", v)),
        ]),
        choice(id(47), &[
            info("FocusPositionHorizontal", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 30|Z 50|Z fc)\b").is_match(cx.model()) && cx.get("AFAreaXPosition").truthy()
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaXPosition") / 260)),
                PrintConv(|v, _| af_point_left_right(v, 19)),
            ]),
            info("FocusPositionHorizontal", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 5|Z 6|Z 6_2|D780)\b").is_match(cx.model())
                        && cx.get("AFAreaXPosition").truthy()
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaXPosition") / 260)),
                PrintConv(|v, _| af_point_left_right(v, 21)),
            ]),
            info("FocusPositionHorizontal", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 7|Z 7_2)\b").is_match(cx.model()) && cx.get("AFAreaXPosition").truthy()
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaXPosition") / 260)),
                PrintConv(|v, _| af_point_left_right(v, 29)),
            ]),
        ]),
        tag(48, "AFAreaYPosition", &[
            Condition(|cx| cx.get("AFCoordinatesAvailable") == 1),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("AFAreaYPosition", v)),
        ]),
        choice(id(49), &[
            info("FocusPositionVertical", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 30|Z 50|Z fc)\b").is_match(cx.model()) && cx.get("AFAreaYPosition").truthy()
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaYPosition") / 286)),
                PrintConv(|v, _| af_point_up_down(v, 11)),
            ]),
            info("FocusPositionVertical", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 5|Z 6|Z 6_2|D780)\b").is_match(cx.model())
                        && cx.get("AFAreaYPosition").truthy()
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaYPosition") / 286)),
                PrintConv(|v, _| af_point_up_down(v, 13)),
            ]),
            info("FocusPositionVertical", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 7|Z 7_2)\b").is_match(cx.model()) && cx.get("AFAreaYPosition").truthy()
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaYPosition") / 292)),
                PrintConv(|v, _| af_point_up_down(v, 17)),
            ]),
        ]),
        tag(50, "AFAreaWidth", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(52, "AFAreaHeight", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        choice(id(56), &[
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 1 && cx.get("AFCoordinatesAvailable") == 0),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "C6 (Center)"),
                    (2, "B6"),
                    (3, "A5"),
                    (4, "D6"),
                    (5, "E5"),
                    (6, "C7"),
                    (7, "B7"),
                    (8, "A6"),
                    (9, "D7"),
                    (10, "E6"),
                    (11, "C5"),
                    (12, "B5"),
                    (13, "A4"),
                    (14, "D5"),
                    (15, "E4"),
                    (16, "C8"),
                    (17, "B8"),
                    (18, "A7"),
                    (19, "D8"),
                    (20, "E7"),
                    (21, "C9"),
                    (22, "B9"),
                    (23, "A8"),
                    (24, "D9"),
                    (25, "E8"),
                    (26, "C10"),
                    (27, "B10"),
                    (28, "A9"),
                    (29, "D10"),
                    (30, "E9"),
                    (31, "C11"),
                    (32, "B11"),
                    (33, "D11"),
                    (34, "C4"),
                    (35, "B4"),
                    (36, "A3"),
                    (37, "D4"),
                    (38, "E3"),
                    (39, "C3"),
                    (40, "B3"),
                    (41, "A2"),
                    (42, "D3"),
                    (43, "E2"),
                    (44, "C2"),
                    (45, "B2"),
                    (46, "A1"),
                    (47, "D2"),
                    (48, "E1"),
                    (49, "C1"),
                    (50, "B1"),
                    (51, "D1"),
                ]),
            ]),
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 8 && cx.get("AFCoordinatesAvailable") == 0),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "E5 (Center)"),
                    (2, "D5"),
                    (3, "C5"),
                    (4, "B5"),
                    (5, "A5"),
                    (6, "F5"),
                    (7, "G5"),
                    (8, "H5"),
                    (9, "I5"),
                    (10, "E6"),
                    (11, "D6"),
                    (12, "C6"),
                    (13, "B6"),
                    (14, "A6"),
                    (15, "F6"),
                    (16, "G6"),
                    (17, "H6"),
                    (18, "I6"),
                    (19, "E4"),
                    (20, "D4"),
                    (21, "C4"),
                    (22, "B4"),
                    (23, "A4"),
                    (24, "F4"),
                    (25, "G4"),
                    (26, "H4"),
                    (27, "I4"),
                    (28, "E7"),
                    (29, "D7"),
                    (30, "C7"),
                    (31, "B7"),
                    (32, "A7"),
                    (33, "F7"),
                    (34, "G7"),
                    (35, "H7"),
                    (36, "I7"),
                    (37, "E3"),
                    (38, "D3"),
                    (39, "C3"),
                    (40, "B3"),
                    (41, "A3"),
                    (42, "F3"),
                    (43, "G3"),
                    (44, "H3"),
                    (45, "I3"),
                    (46, "E8"),
                    (47, "D8"),
                    (48, "C8"),
                    (49, "B8"),
                    (50, "A8"),
                    (51, "F8"),
                    (52, "G8"),
                    (53, "H8"),
                    (54, "I8"),
                    (55, "E2"),
                    (56, "D2"),
                    (57, "C2"),
                    (58, "B2"),
                    (59, "A2"),
                    (60, "F2"),
                    (61, "G2"),
                    (62, "H2"),
                    (63, "I2"),
                    (64, "E9"),
                    (65, "D9"),
                    (66, "C9"),
                    (67, "B9"),
                    (68, "A9"),
                    (69, "F9"),
                    (70, "G9"),
                    (71, "H9"),
                    (72, "I9"),
                    (73, "E1"),
                    (74, "D1"),
                    (75, "C1"),
                    (76, "B1"),
                    (77, "A1"),
                    (78, "F1"),
                    (79, "G1"),
                    (80, "H1"),
                    (81, "I1"),
                ]),
            ]),
            info("PrimaryAFPoint", &[
                Condition(|cx| cx.get("FocusPointSchema") == 9 && cx.get("AFCoordinatesAvailable") == 0),
                PrintMap(&[
                    (0, "(none)"),
                    (1, "D8 (Center)"),
                    (2, "C8"),
                    (3, "B8"),
                    (4, "A8"),
                    (5, "E8"),
                    (6, "F8"),
                    (7, "G8"),
                    (8, "D9"),
                    (9, "C9"),
                    (10, "B9"),
                    (11, "A9"),
                    (12, "E9"),
                    (13, "F9"),
                    (14, "G9"),
                    (15, "D10"),
                    (16, "C10"),
                    (17, "B10"),
                    (18, "A10"),
                    (19, "E10"),
                    (20, "F10"),
                    (21, "G10"),
                    (22, "D7"),
                    (23, "C7"),
                    (24, "B7"),
                    (25, "A7"),
                    (26, "E7"),
                    (27, "F7"),
                    (28, "G7"),
                    (29, "D6"),
                    (30, "C6"),
                    (31, "B6"),
                    (32, "A6"),
                    (33, "E6"),
                    (34, "F6"),
                    (35, "G6"),
                    (36, "D11"),
                    (37, "C11"),
                    (38, "B11"),
                    (39, "A11"),
                    (40, "E11"),
                    (41, "F11"),
                    (42, "G11"),
                    (43, "D12"),
                    (44, "C12"),
                    (45, "B12"),
                    (46, "A12"),
                    (47, "E12"),
                    (48, "F12"),
                    (49, "G12"),
                    (50, "D13"),
                    (51, "C13"),
                    (52, "B13"),
                    (53, "A13"),
                    (54, "E13"),
                    (55, "F13"),
                    (56, "G13"),
                    (57, "D14"),
                    (58, "C14"),
                    (59, "B14"),
                    (60, "A14"),
                    (61, "E14"),
                    (62, "F14"),
                    (63, "G14"),
                    (64, "D15"),
                    (65, "C15"),
                    (66, "B15"),
                    (67, "A15"),
                    (68, "E15"),
                    (69, "F15"),
                    (70, "G15"),
                    (71, "D5"),
                    (72, "C5"),
                    (73, "B5"),
                    (74, "A5"),
                    (75, "E5"),
                    (76, "F5"),
                    (77, "G5"),
                    (78, "D4"),
                    (79, "C4"),
                    (80, "B4"),
                    (81, "A4"),
                    (82, "E4"),
                    (83, "F4"),
                    (84, "G4"),
                    (85, "D3"),
                    (86, "C3"),
                    (87, "B3"),
                    (88, "A3"),
                    (89, "E3"),
                    (90, "F3"),
                    (91, "G3"),
                    (92, "D2"),
                    (93, "C2"),
                    (94, "B2"),
                    (95, "A2"),
                    (96, "E2"),
                    (97, "F2"),
                    (98, "G2"),
                    (99, "D1"),
                    (100, "C1"),
                    (101, "B1"),
                    (102, "A1"),
                    (103, "E1"),
                    (104, "F1"),
                    (105, "G1"),
                ]),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::AFInfo2V0300")
};

pub static AF_INFO2_V0400: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0), id(4), id(5), id(7), id(66), id(68)],
    tags: &[
        tag(0, "AFInfo2Version", &[Format("undef[4]"), NotWritable, RawConv(|v, cx| cx.keep("AFInfo2Version", v))]),
        tag(4, "AFDetectionMethod", &[
            RawConv(|v, cx| cx.keep("AFDetectionMethod", v)),
            PrintMap(AF_DETECTION_METHOD),
        ]),
        tag(5, "AFAreaMode", &[
            RawConv(|v, cx| cx.keep("AFAreaModeUsed", v)),
            PrintMap(&[
                (192, "Pinpoint"),
                (193, "Single"),
                (195, "Wide (S)"),
                (196, "Wide (L)"),
                (197, "Auto"),
                (204, "Dynamic Area (S)"),
                (205, "Dynamic Area (M)"),
                (206, "Dynamic Area (L)"),
                (207, "3D-tracking"),
                (208, "Wide (C1/C2)"),
            ]),
        ]),
        tag(7, "AFCoordinatesAvailable", &[RawConv(|v, cx| cx.keep("AFCoordinatesAvailable", v)), PrintMap(NO_YES)]),
        choice(id(10), &[
            info("AFPointsUsed", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 8|Z 9)\b").is_match(cx.model())
                        && (cx.get("AFAreaModeUsed") == 197 || cx.get("AFAreaModeUsed") == 207)
                }),
                Format("undef[51]"),
                ValueConv(|v, _| unpack(repeat("H2", 51), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS405)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS405)),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z6_3|Z f|Z5_2|ZR)\b").is_match(cx.model())
                        && (cx.get("AFAreaModeUsed") == 197 || cx.get("AFAreaModeUsed") == 207)
                }),
                Format("undef[38]"),
                ValueConv(|v, _| unpack(repeat("H2", 38), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS299)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS299)),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON Z50_2\b").is_match(cx.model())
                        && (cx.get("AFAreaModeUsed") == 197 || cx.get("AFAreaModeUsed") == 207)
                }),
                Format("undef[29]"),
                ValueConv(|v, _| unpack(repeat("H2", 29), v).join(" ")),
                ValueConvInv(af_points_used_value_inv),
                PrintConv(|v, _| print_af_points(v, AF_POINTS231)),
                PrintConvInv(|v, _| print_af_points_inv(v, AF_POINTS231)),
            ]),
        ]),
        tag(62, "AFImageWidth", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(64, "AFImageHeight", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(66, "AFAreaXPosition", &[
            Condition(|cx| cx.get("AFCoordinatesAvailable") == 1),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("AFAreaXPosition", v)),
        ]),
        choice(id(67), &[
            info("FocusPositionHorizontal", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON Z50_2\b").is_match(cx.model())
                        && cx.get("AFAreaXPosition").truthy()
                        && cx.get("AFAreaXPosition") != 0
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaXPosition") / 260)),
                PrintConv(|v, _| af_point_left_right(v, 19)),
            ]),
            info("FocusPositionHorizontal", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z6_3|Z f|Z5_2|ZR)\b").is_match(cx.model())
                        && cx.get("AFAreaXPosition").truthy()
                        && cx.get("AFAreaXPosition") != 0
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaXPosition") / 260)),
                PrintConv(|v, _| af_point_left_right(v, 21)),
            ]),
            info("FocusPositionHorizontal", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 8|Z 9)\b").is_match(cx.model())
                        && cx.get("AFAreaXPosition").truthy()
                        && cx.get("AFAreaXPosition") != 0
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaXPosition") / 260)),
                PrintConv(|v, _| af_point_left_right(v, 29)),
            ]),
        ]),
        tag(68, "AFAreaYPosition", &[
            Condition(|cx| cx.get("AFCoordinatesAvailable") == 1),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("AFAreaYPosition", v)),
        ]),
        choice(id(69), &[
            info("FocusPositionVertical", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON Z50_2\b").is_match(cx.model())
                        && cx.get("AFAreaYPosition").truthy()
                        && cx.get("AFAreaYPosition") != 0
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaYPosition") / 286)),
                PrintConv(|v, _| af_point_up_down(v, 11)),
            ]),
            info("FocusPositionVertical", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z6_3|Z f|Z5_2|ZR)\b").is_match(cx.model())
                        && cx.get("AFAreaYPosition").truthy()
                        && cx.get("AFAreaYPosition") != 0
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaYPosition") / 286)),
                PrintConv(|v, _| af_point_up_down(v, 13)),
            ]),
            info("FocusPositionVertical", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON (Z 8|Z 9)\b").is_match(cx.model())
                        && cx.get("AFAreaYPosition").truthy()
                        && cx.get("AFAreaYPosition") != 0
                }),
                ValueConv(|_, cx| int(cx.get("AFAreaYPosition") / 292)),
                PrintConv(|v, _| af_point_up_down(v, 17)),
            ]),
        ]),
        tag(70, "AFAreaWidth", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(72, "AFAreaHeight", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(74, "FocusResult", &[PrintMap(&[(0, "Out of Focus"), (1, "Focus")])]),
    ],
    ..TableDef::binary_rw("Nikon::AFInfo2V0400")
};

/// Nikon AF fine-tune information.
pub static AF_TUNE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "AFFineTune", &[PrintMap(&[(0, "Off"), (1, "On (1)"), (2, "On (2)"), (3, "On (Zoom)")])]),
        tag(1, "AFFineTuneIndex", &[
            PrintConv(|v, _| if v == 255 { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| if v == "n/a" { 255.into() } else { v.clone() }),
        ]),
        tag(2, "AFFineTuneAdj", &[
            Priority(0),
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(3, "AFFineTuneAdjTele", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::AFTune")
};

/// Nikon metadata in AVI videos.
pub static AVI: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    tags: &[
        key("nctg", "NikonTags", &[SubTable(&AVI_TAGS)]),
        key("ncth", "ThumbnailImage", &[Group2("Preview"), Binary]),
        key("ncvr", "NikonVers", &[SubTable(&AVI_VERS)]),
        key("ncvw", "PreviewImage", &[Group2("Preview"), Binary, RawConv(|v, _| when(v.len() != 0, v))]),
    ],
    ..TableDef::new("Nikon::AVI")
};

/// Tags in AVI videos.
pub static AVI_TAGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_avi),
    format: "string",
    tags: &[
        tag(0x0003, "Make", &[]),
        tag(0x0004, "Model", &[]),
        tag(0x0005, "Software", &[Format("undef"), ValueConv(|v, _| v.tr("\0", "", "d"))]),
        tag(0x0006, "Equipment", &[]),
        tag(0x0007, "Orientation", &[Group2("Image"), Format("int16u"), PrintMap(exif::ORIENTATION)]),
        tag(0x0008, "ExposureTime", &[
            Group2("Image"),
            Format("rational64u"),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(0x0009, "FNumber", &[Group2("Image"), Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x000a, "ExposureCompensation", &[
            Group2("Image"),
            Format("rational64s"),
            PrintConv(|v, _| print_fraction(v)),
        ]),
        tag(0x000b, "MaxApertureValue", &[
            Format("rational64u"),
            ValueConv(|v, _| pow(2, v / 2)),
            PrintConv(|v, _| sprintf!("%.1f", v)),
        ]),
        tag(0x000c, "MeteringMode", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Unknown"),
                (1, "Average"),
                (2, "Center-weighted average"),
                (3, "Spot"),
                (4, "Multi-spot"),
                (5, "Multi-segment"),
                (6, "Partial"),
                (255, "Other"),
            ]),
        ]),
        tag(0x000d, "Nikon_AVITags_0x000d", &[Unknown, Hidden, Format("int16u")]),
        tag(0x000e, "Nikon_AVITags_0x000e", &[Unknown, Hidden, Format("int16u")]),
        tag(0x000f, "FocalLength", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        tag(0x0010, "XResolution", &[Group2("Image"), Format("rational64u")]),
        tag(0x0011, "YResolution", &[Group2("Image"), Format("rational64u")]),
        tag(0x0012, "ResolutionUnit", &[
            Group2("Image"),
            Format("int16u"),
            PrintMap(&[(1, "None"), (2, "inches"), (3, "cm")]),
        ]),
        tag(0x0013, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            PrintConv(print_date),
        ]),
        tag(0x0014, "CreateDate", &[Group2("Time"), PrintConv(print_date)]),
        tag(0x0015, "Nikon_AVITags_0x0015", &[Unknown, Hidden, Format("int16u")]),
        tag(0x0016, "Duration", &[Format("rational64u"), PrintConv(|v, _| cat![v, " s"])]),
        tag(0x0017, "Nikon_AVITags_0x0017", &[Unknown, Hidden, Format("int16u")]),
        tag(0x0018, "FocusMode", &[]),
        tag(0x0019, "Nikon_AVITags_0x0019", &[Unknown, Hidden, Format("int32s")]),
        tag(0x001b, "DigitalZoom", &[Format("rational64u")]),
        tag(0x001c, "Nikon_AVITags_0x001c", &[Unknown, Hidden, Format("rational64u")]),
        tag(0x001d, "ColorMode", &[]),
        tag(0x001e, "Sharpness", &[]),
        tag(0x001f, "WhiteBalance", &[]),
        tag(0x0020, "NoiseReduction", &[]),
        tag(0x801a, "Nikon_AVITags_0x801a", &[Unknown, Hidden, Format("int32s")]),
    ],
    ..TableDef::new("Nikon::AVITags")
};

/// Version information in AVI videos.
pub static AVI_VERS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    process: Some(process_nikon_avi),
    format: "string",
    tags: &[
        tag(0x0001, "MakerNoteType", &[]),
        tag(0x0002, "MakerNoteVersion", &[Format("int8u"), ValueConv(|v, _| v.words().reversed().join("."))]),
    ],
    ..TableDef::new("Nikon::AVIVers")
};

pub static SUBJECT_DETECTION_Z9: Names = &[
    (0, "Off"),
    (1, "Auto"),
    (2, "People"),
    (3, "Animals"),
    (4, "Vehicles"),
    (5, "Birds"),
    (6, "Airplanes"),
    (7, "Faces"),
];

pub static AUTO_CAPTURE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "AutoCapturedFrame", &[
            RawConv(|v, cx| cx.keep("AutoCapturedFrame", v)),
            PrintMap(&[(0, "No"), (5, "Yes")]),
        ]),
        tag(1, "AutoCaptureCriteria", &[
            Condition(auto_capture_criteria_condition),
            PrintConv(|v, _| {
                let t = Value::from("");
                cat![t, bits(v, &[(0, "Distance"), (1, "Motion"), (2, "Subject Detection")], 32)]
            }),
        ]),
        tag(55, "AutoCaptureRecordingTime", &[
            Condition(auto_capture_criteria_condition),
            PrintMap(&[
                (0, "1 Sec"),
                (1, "3 Sec"),
                (2, "5 Sec"),
                (4, "30 Sec"),
                (5, "No Limit"),
                (6, "2 Sec"),
                (7, "10 Sec"),
                (8, "20 Sec"),
                (9, "1 Min"),
                (10, "3 Min"),
                (11, "5 Min"),
                (12, "10 Min"),
                (13, "30 Min"),
            ]),
        ]),
        tag(56, "AutoCaptureWaitTime", &[
            Condition(auto_capture_criteria_condition),
            PrintMap(&[
                (0, "No Wait"),
                (1, "10 Sec"),
                (2, "30 Sec"),
                (3, "1 Min"),
                (4, "5 Min"),
                (5, "10 Min"),
                (6, "30 Min"),
                (7, "1 Sec"),
                (8, "2 Sec"),
                (9, "3 Sec"),
                (10, "5 Sec"),
                (11, "20 Sec"),
                (12, "3 Min"),
            ]),
        ]),
        tag(74, "AutoCaptureDistanceFar", &[
            Condition(auto_capture_criteria_condition),
            PrintConv(|v, _| sprintf!("%.1f m", v / 10)),
        ]),
        tag(78, "AutoCaptureDistanceNear", &[
            Condition(auto_capture_criteria_condition),
            PrintConv(|v, _| sprintf!("%.1f m", v / 10)),
        ]),
        tag(95, "AutoCaptureCriteriaMotionDirection", &[
            Condition(auto_capture_criteria_condition),
            PrintConv(|v, _| {
                if v == "255" {
                    return "All".into();
                }
                let t = Value::from("");
                cat![
                    t,
                    bits(
                        v,
                        &[
                            (0, "Top Left"),
                            (1, "Top Right"),
                            (2, "Bottom Left"),
                            (3, "Bottom Right"),
                            (4, "Left"),
                            (5, "Right"),
                            (6, "Top Center"),
                            (7, "Bottom Center"),
                        ],
                        32,
                    ),
                ]
            }),
        ]),
        tag(99, "AutoCaptureCriteriaMotionSpeed", &[Condition(auto_capture_criteria_condition)]),
        tag(100, "AutoCaptureCriteriaMotionSize", &[Condition(auto_capture_criteria_condition)]),
        tag(105, "AutoCaptureCriteriaSubjectSize", &[Condition(auto_capture_criteria_condition)]),
        tag(106, "AutoCaptureCriteriaSubjectType", &[
            Condition(auto_capture_criteria_condition),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
            PrintMap(SUBJECT_DETECTION_Z9),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::AutoCaptureInfo")
};

pub static BAROMETER_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Location"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "BarometerInfoVersion", &[Format("undef[4]"), NotWritable]),
        tag(6, "Altitude", &[
            Format("int32s"),
            PrintConv(|v, _| cat![v, " m"]),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::BarometerInfo")
};

pub static BRACKETING_INFO_D500: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(15, "AEBracketingSteps", &[
            Condition(|cx| cx.get("FILE_TYPE") != "TIFF"),
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0, "AE Bracketing Disabled"),
                (0x20, "AE Bracketing Disabled"),
                (0x30, "AE Bracketing Disabled"),
                (0x40, "AE Bracketing Disabled"),
                (0x50, "AE Bracketing Disabled"),
                (0x81, "+3F0.3"),
                (0x82, "-3F0.3"),
                (0x83, "+2F0.3"),
                (0x84, "-2F0.3"),
                (0x85, "3F0.3"),
                (0x86, "5F0.3"),
                (0x87, "7F0.3"),
                (0x88, "9F0.3"),
                (0x91, "+3F0.5"),
                (0x92, "-3F0.5"),
                (0x93, "+2F0.5"),
                (0x94, "-2F0.5"),
                (0x95, "3F0.5"),
                (0x96, "5F0.5"),
                (0x97, "7F0.5"),
                (0x98, "9F0.5"),
                (0xa1, "+3F0.7"),
                (0xa2, "-3F0.7"),
                (0xa3, "+2F0.7"),
                (0xa4, "-2F0.7"),
                (0xa5, "3F0.7"),
                (0xa6, "5F0.7"),
                (0xa7, "7F0.7"),
                (0xa8, "9F0.7"),
                (0xb1, "+3F1"),
                (0xb2, "-3F1"),
                (0xb3, "+2F1"),
                (0xb4, "-2F1"),
                (0xb5, "3F1"),
                (0xb6, "5F1"),
                (0xb7, "7F1"),
                (0xb8, "9F1"),
                (0xc1, "+3F2"),
                (0xc2, "-3F2"),
                (0xc3, "+2F2"),
                (0xc4, "-2F2"),
                (0xc5, "3F2"),
                (0xc6, "5F2"),
                (0xd1, "+3F3"),
                (0xd2, "-3F3"),
                (0xd3, "+2F3"),
                (0xd4, "-2F3"),
                (0xd5, "3F3"),
                (0xd6, "5F3"),
            ]),
        ]),
        tag(16, "WBBracketingSteps", &[
            Condition(|cx| cx.get("FILE_TYPE") != "TIFF"),
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0, "WB Bracketing Disabled"),
                (1, "b3F 1"),
                (2, "A3F 1"),
                (3, "b2F 1"),
                (4, "A2F 1"),
                (5, "3F 1"),
                (6, "5F 1"),
                (7, "7F 1"),
                (8, "9F 1"),
                (0x10, "0F 2"),
                (0x11, "b3F 2"),
                (0x12, "A3F 2"),
                (0x13, "b2F 2"),
                (0x14, "A2F 2"),
                (0x15, "3F 2"),
                (0x16, "5F 2"),
                (0x17, "7F 2"),
                (0x18, "9F 2"),
                (0x20, "0F 3"),
                (0x21, "b3F 3"),
                (0x22, "A3F 3"),
                (0x23, "b2F 3"),
                (0x24, "A2F 3"),
                (0x25, "3F 3"),
                (0x26, "5F 3"),
                (0x27, "7F 3"),
                (0x28, "9F 3"),
            ]),
        ]),
        tag(23, "ADLBracketingStep", &[
            Mask(0xf0),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Normal"), (3, "High"), (4, "Extra High"), (8, "Auto")]),
        ]),
        tag(24, "ADLBracketingType", &[
            Mask(0xf),
            PrintMap(&[(0, "Off"), (1, "2 Shots"), (2, "3 Shots"), (3, "4 Shots"), (4, "5 Shots")]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::BracketingInfoD500")
};

pub static BRACKETING_INFO_D810: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(15, "AEBracketingSteps", &[
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0, "AE Bracketing Disabled"),
                (0x20, "AE Bracketing Disabled"),
                (0x30, "AE Bracketing Disabled"),
                (0x40, "AE Bracketing Disabled"),
                (0x50, "AE Bracketing Disabled"),
                (0x81, "+3F0.3"),
                (0x82, "-3F0.3"),
                (0x83, "+2F0.3"),
                (0x84, "-2F0.3"),
                (0x85, "3F0.3"),
                (0x86, "5F0.3"),
                (0x87, "7F0.3"),
                (0x88, "9F0.3"),
                (0x91, "+3F0.5"),
                (0x92, "-3F0.5"),
                (0x93, "+2F0.5"),
                (0x94, "-2F0.5"),
                (0x95, "3F0.5"),
                (0x96, "5F0.5"),
                (0x97, "7F0.5"),
                (0x98, "9F0.5"),
                (0xa1, "+3F0.7"),
                (0xa2, "-3F0.7"),
                (0xa3, "+2F0.7"),
                (0xa4, "-2F0.7"),
                (0xa5, "3F0.7"),
                (0xa6, "5F0.7"),
                (0xa7, "7F0.7"),
                (0xa8, "9F0.7"),
                (0xb1, "+3F1"),
                (0xb2, "-3F1"),
                (0xb3, "+2F1"),
                (0xb4, "-2F1"),
                (0xb5, "3F1"),
                (0xb6, "5F1"),
                (0xb7, "7F1"),
                (0xb8, "9F1"),
                (0xc1, "+3F2"),
                (0xc2, "-3F2"),
                (0xc3, "+2F2"),
                (0xc4, "-2F2"),
                (0xc5, "3F2"),
                (0xc6, "5F2"),
                (0xd1, "+3F3"),
                (0xd2, "-3F3"),
                (0xd3, "+2F3"),
                (0xd4, "-2F3"),
                (0xd5, "3F3"),
                (0xd6, "5F3"),
            ]),
        ]),
        tag(16, "WBBracketingSteps", &[
            Condition(|cx| cx.get("FILE_TYPE") != "TIFF"),
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0, "WB Bracketing Disabled"),
                (1, "b3F 1"),
                (2, "A3F 1"),
                (3, "b2F 1"),
                (4, "A2F 1"),
                (5, "3F 1"),
                (6, "5F 1"),
                (7, "7F 1"),
                (8, "9F 1"),
                (0x10, "0F 2"),
                (0x11, "b3F 2"),
                (0x12, "A3F 2"),
                (0x13, "b2F 2"),
                (0x14, "A2F 2"),
                (0x15, "3F 2"),
                (0x16, "5F 2"),
                (0x17, "7F 2"),
                (0x18, "9F 2"),
                (0x20, "0F 3"),
                (0x21, "b3F 3"),
                (0x22, "A3F 3"),
                (0x23, "b2F 3"),
                (0x24, "A2F 3"),
                (0x25, "3F 3"),
                (0x26, "5F 3"),
                (0x27, "7F 3"),
                (0x28, "9F 3"),
            ]),
        ]),
        tag(23, "NikonMeteringMode", &[
            Mask(0x3),
            PrintMap(&[(0, "Matrix"), (1, "Center"), (2, "Spot"), (3, "Highlight")]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::BracketingInfoD810")
};

pub static CAPTURE_OFFSETS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_capture_offsets),
    tags: &[
        tag(0x0001, "IFD0_Offset", &[]),
        tag(0x0002, "PreviewIFD_Offset", &[]),
        tag(0x0003, "SubIFD_Offset", &[]),
    ],
    ..TableDef::new("Nikon::CaptureOffsets")
};

pub static CAPTURE_OUTPUT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(2, "OutputImageWidth", &[]), tag(3, "OutputImageHeight", &[]), tag(4, "OutputResolution", &[])],
    ..TableDef::binary_rw("Nikon::CaptureOutput")
};

pub static CHROMATIC_ABERRATION_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "ChromaticAberrationCorrectionVersion", &[Format("string[4]")]),
        tag(20, "ChromaticAberrationRedCoefficient1", &[
            Format("rational64s"),
            PrintConv(|v, _| sprintf!("%.6f", v)),
        ]),
        tag(28, "ChromaticAberrationRedCoefficient2", &[
            Format("rational64s"),
            PrintConv(|v, _| sprintf!("%.6f", v)),
        ]),
        tag(44, "ChromaticAberrationRedCoefficient3", &[
            Format("rational64s"),
            PrintConv(|v, _| sprintf!("%.6f", v)),
        ]),
        tag(56, "ChromaticAberrationBlueCoefficient1", &[
            Format("rational64s"),
            PrintConv(|v, _| sprintf!("%.6f", v)),
        ]),
        tag(64, "ChromaticAberrationBlueCoefficient2", &[
            Format("rational64s"),
            PrintConv(|v, _| sprintf!("%.6f", v)),
        ]),
        tag(80, "ChromaticAberrationBlueCoefficient3", &[
            Format("rational64s"),
            PrintConv(|v, _| sprintf!("%.6f", v)),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::ChromaticAberrationInfo")
};

pub static COLOR_BALANCE1: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "WB_RBGGLevels", &[Protected(1), Format("int16u[4]")])],
    ..TableDef::binary_rw("Nikon::ColorBalance1")
};

pub static COLOR_BALANCE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "WB_RGGBLevels", &[Protected(1), Format("int16u[4]")])],
    ..TableDef::binary_rw("Nikon::ColorBalance2")
};

pub static COLOR_BALANCE3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "WB_RGBGLevels", &[Protected(1), Format("int16u[4]")])],
    ..TableDef::binary_rw("Nikon::ColorBalance3")
};

pub static COLOR_BALANCE4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "WB_GRBGLevels", &[Protected(1), Format("int16u[4]")])],
    ..TableDef::binary_rw("Nikon::ColorBalance4")
};

pub static COLOR_BALANCE_A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(624, "WB_RBLevels", &[Protected(1), Format("int16u[2]")]),
        tag(626, "WB_RBLevelsAuto", &[Protected(1), Format("int16u[2]")]),
        tag(628, "WB_RBLevelsDaylight", &[Protected(1), Format("int16u[14]")]),
        tag(642, "WB_RBLevelsIncandescent", &[Protected(1), Format("int16u[14]")]),
        tag(656, "WB_RBLevelsFluorescent", &[Protected(1), Format("int16u[6]")]),
        tag(662, "WB_RBLevelsCloudy", &[Protected(1), Format("int16u[14]")]),
        tag(676, "WB_RBLevelsFlash", &[Protected(1), Format("int16u[14]")]),
        tag(690, "WB_RBLevelsShade", &[Condition(|cx| cx.model() != "E8700"), Protected(1), Format("int16u[14]")]),
    ],
    ..TableDef::binary_rw("Nikon::ColorBalanceA")
};

pub static COLOR_BALANCE_B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(4, "ColorBalanceVersion", &[Format("undef[4]")]),
        tag(5096, "WB_RGGBLevels", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(5112, "WB_RGGBLevelsDaylight", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(5128, "WB_RGGBLevelsCloudy", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(5160, "WB_RGGBLevelsTungsten", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(5176, "WB_RGGBLevelsFluorescentW", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(5192, "WB_RGGBLevelsFlash", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(5224, "WB_RGGBLevelsCustom", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(5240, "WB_RGGBLevelsAuto", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::ColorBalanceB")
};

pub static COLOR_BALANCE_C: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(4)],
    tags: &[
        tag(4, "ColorBalanceVersion", &[Format("undef[4]"), RawConv(|v, cx| cx.keep("ColorBalanceVersion", v))]),
        tag(32, "BlackLevel", &[Format("int16u")]),
        tag(56, "WB_RGGBLevels", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(76, "WB_RGGBLevelsDaylight", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(96, "WB_RGGBLevelsCloudy", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(116, "WB_RGGBLevelsShade", &[
            Condition(|cx| text_ge(cx.get("ColorBalanceVersion"), "0104")),
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(136, "WB_RGGBLevelsTungsten", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(156, "WB_RGGBLevelsFluorescentW", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(176, "WB_RGGBLevelsFluorescentN", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(196, "WB_RGGBLevelsFluorescentD", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(216, "WB_RGGBLevelsHTMercury", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(256, "WB_RGGBLevelsCustom", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
        tag(276, "WB_RGGBLevelsAuto", &[
            Protected(1),
            Format("int32u[4]"),
            ValueConv(wb_rggb_levels_value),
            ValueConvInv(wb_rggb_levels_value_inv),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::ColorBalanceC")
};

pub static COLOR_BALANCE_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "ColorBalanceVersion", &[Format("undef[4]")])],
    ..TableDef::binary_rw("Nikon::ColorBalanceUnknown")
};

pub static COLOR_BALANCE_UNKNOWN2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "ColorBalanceVersion", &[Format("undef[4]")])],
    ..TableDef::binary_rw("Nikon::ColorBalanceUnknown2")
};

pub static OFF_ON: Names = &[(0, "Off"), (1, "On")];

/// Nikon composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Camera"],
    tags: &[
        key("AutoFocus", "", &[
            Require(&[(0, "Nikon:FocusMode")]),
            ValueConv(|_, cx| Value::from(if re!("(?i)^Manual").is_match(&cx.val[0]) { 0 } else { 1 })),
            PrintMap(OFF_ON),
        ]),
        key("ContrastDetectAF", "", &[
            Require(&[(0, "Nikon:FocusMode"), (1, "Nikon:AFDetectionMethod")]),
            ValueConv(|_, cx| Value::from(if !re!("(?i)^Manual").is_match(&cx.val[0]) && cx.val[1] == 1 {
                1
            } else {
                0
            })),
            PrintMap(OFF_ON),
        ]),
        key("LensID", "", &[
            Require(&[
                (0, "Nikon:LensIDNumber"),
                (1, "LensFStops"),
                (2, "MinFocalLength"),
                (3, "MaxFocalLength"),
                (4, "MaxApertureAtMinFocal"),
                (5, "MaxApertureAtMaxFocal"),
                (6, "MCUVersion"),
                (7, "Nikon:LensType"),
            ]),
            ValueConv(|_, cx| sprintf!("%.2X %.2X %.2X %.2X %.2X %.2X %.2X %.2X", cx.raw)),
            PrintLookup(&NIKON_LENS_IDS),
        ]),
        key("LensSpec", "", &[
            Require(&[(0, "Nikon:Lens"), (1, "Nikon:LensType")]),
            ValueConv(|_, cx| cat![cx.val[0], " ", cx.val[1]]),
            PrintConv(|_, cx| cat![cx.prt[0], " ", cx.prt[1]]),
        ]),
        key("PhaseDetectAF", "", &[
            Require(&[(0, "Nikon:FocusPointSchema"), (1, "Nikon:AFDetectionMethod")]),
            ValueConv(|_, cx| if cx.val[1] == 0 { cx.val[0].clone() } else { 0.into() }),
            PrintMap(&[
                (0, "Off"),
                (1, "On (51-point)"),
                (2, "On (11-point)"),
                (3, "On (39-point)"),
                (7, "On (153-point)"),
                (9, "On (105-point)"),
            ]),
        ]),
    ],
    ..TableDef::new("Nikon::Composite")
};

pub static CUSTOM_SETTINGS_D500: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0)],
    more: &[("VARS", Data::Map(&[("ALLOW_REPROCESS", Data::Int(1))]))],
    tags: &[choice(id(0), &[
        info("CustomSettingsD5", &[
            Condition(|cx| re!(r"\bD5\b").is_match(cx.model())),
            Format("undef[90]"),
            SubTable(&nikon_custom::SETTINGS_D5),
        ]),
        info("CustomSettingsD500", &[Format("undef[90]"), SubTable(&nikon_custom::SETTINGS_D500)]),
    ])],
    ..TableDef::binary_rw("Nikon::CustomSettingsD500")
};

/// Distortion information.
pub static DISTORT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "DistortionVersion", &[Unknown, Format("undef[4]"), NotWritable]),
        tag(4, "AutoDistortionControl", &[PrintMap(&[(0, "Off"), (1, "On"), (2, "On (underwater)")])]),
    ],
    ..TableDef::binary_rw("Nikon::DistortInfo")
};

pub static DISTORTION_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "DistortionCorrectionVersion", &[Format("string[4]")]),
        tag(4, "DistortionCorrection", &[
            Format("int8u"),
            PrintMap(&[(0, "No Lens Attached"), (1, "On (Optional)"), (2, "Off"), (3, "On (Required)")]),
        ]),
        tag(20, "RadialDistortionCoefficient1", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.5f", v))]),
        tag(28, "RadialDistortionCoefficient2", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.5f", v))]),
        tag(36, "RadialDistortionCoefficient3", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.5f", v))]),
        tag(64, "RadialDistortionCoefficient4", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.5f", v))]),
    ],
    ..TableDef::binary_rw("Nikon::DistortionInfo")
};

/// Face detection information.
pub static FACE_DETECT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(3)],
    tags: &[
        tag(1, "FaceDetectFrameSize", &[Format("int16u[2]")]),
        tag(3, "FacesDetected", &[DataMember("FacesDetected"), RawConv(|v, cx| cx.keep("FacesDetected", v))]),
        tag(4, "Face1Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 1, v))]),
        tag(8, "Face2Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 2, v))]),
        tag(12, "Face3Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 3, v))]),
        tag(16, "Face4Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 4, v))]),
        tag(20, "Face5Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 5, v))]),
        tag(24, "Face6Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 6, v))]),
        tag(28, "Face7Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 7, v))]),
        tag(32, "Face8Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 8, v))]),
        tag(36, "Face9Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 9, v))]),
        tag(40, "Face10Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 10, v))]),
        tag(44, "Face11Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 11, v))]),
        tag(48, "Face12Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 12, v))]),
    ],
    ..TableDef::binary_rw("Nikon::FaceDetect")
};

/// Nikon File information - D60, D3 and D300.
pub static FILE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "FileInfoVersion", &[Format("undef[4]"), NotWritable]),
        tag(2, "MemoryCardNumber", &[]),
        tag(3, "DirectoryNumber", &[PrintConv(|v, _| sprintf!("%.3d", v)), PrintConvInv(|v, _| v.clone())]),
        tag(4, "FileNumber", &[PrintConv(|v, _| sprintf!("%.4d", v)), PrintConvInv(|v, _| v.clone())]),
    ],
    ..TableDef::binary_rw("Nikon::FileInfo")
};

/// Flash firmware decoding.
pub static FLASH_FIRMWARE: Lookup = Lookup {
    texts: &[
        ("0 0", "n/a"),
        ("1 1", "1.01 (SB-800 or Metz 58 AF-1)"),
        ("1 3", "1.03 (SB-800)"),
        ("14 3", "14.03 (SB-5000)"),
        ("2 1", "2.01 (SB-800)"),
        ("2 4", "2.04 (SB-600)"),
        ("2 5", "2.05 (SB-600)"),
        ("3 1", "3.01 (SU-800 Remote Commander)"),
        ("4 1", "4.01 (SB-400)"),
        ("4 2", "4.02 (SB-400)"),
        ("4 4", "4.04 (SB-400)"),
        ("5 1", "5.01 (SB-900)"),
        ("5 2", "5.02 (SB-900)"),
        ("6 1", "6.01 (SB-700)"),
        ("7 1", "7.01 (SB-910)"),
    ],
    other: Some(|v, inverse, _| {
        if !inverse {
            return sprintf!("%d.%.2d (Unknown model)", v.words());
        }
        re!(r"(\d+)\.(\d+)").captures(v).map_or("0 0".into(), |c| cat![c[1], " ", c[2]])
    }),
    ..Lookup::EMPTY
};

/// Flash Guide Number (GN) distance settings.
pub static FLASH_GN_DISTANCE: Names = &[
    (0, "0"),
    (1, "0.1 m"),
    (2, "0.2 m"),
    (3, "0.3 m"),
    (4, "0.4 m"),
    (5, "0.5 m"),
    (6, "0.6 m"),
    (7, "0.7 m"),
    (8, "0.8 m"),
    (9, "0.9 m"),
    (10, "1.0 m"),
    (11, "1.1 m"),
    (12, "1.3 m"),
    (13, "1.4 m"),
    (14, "1.6 m"),
    (15, "1.8 m"),
    (16, "2.0 m"),
    (17, "2.2 m"),
    (18, "2.5 m"),
    (19, "2.8 m"),
    (20, "3.2 m"),
    (21, "3.6 m"),
    (22, "4.0 m"),
    (23, "4.5 m"),
    (24, "5.0 m"),
    (25, "5.6 m"),
    (26, "6.3 m"),
    (27, "7.1 m"),
    (28, "8.0 m"),
    (29, "9.0 m"),
    (30, "10.0 m"),
    (31, "11.0 m"),
    (32, "13.0 m"),
    (33, "14.0 m"),
    (34, "16.0 m"),
    (35, "18.0 m"),
    (36, "20.0 m"),
    (255, "n/a"),
];

/// Flash control mode values.
pub static FLASH_CONTROL_MODE: Names = &[
    (0, "Off"),
    (1, "iTTL-BL"),
    (2, "iTTL"),
    (3, "Auto Aperture"),
    (4, "Automatic"),
    (5, "GN (distance priority)"),
    (6, "Manual"),
    (7, "Repeating Flash"),
];

/// Flash information.
pub static FLASH_INFO0100: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[text_id("9.2"), id(15), id(16)],
    tags: &[
        tag(0, "FlashInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "FlashSource", &[PrintMap(&[(0, "None"), (1, "External"), (2, "Internal")])]),
        tag(6, "ExternalFlashFirmware", &[Format("int8u[2]"), PrintLookup(&FLASH_FIRMWARE)]),
        tag(8, "ExternalFlashFlags", &[PrintLookup(&Lookup {
            numbers: &[(0, "(none)")],
            bits: Some(&[(0, "Fired"), (2, "Bounce Flash"), (4, "Wide Flash Adapter"), (5, "Dome Diffuser")]),
            ..Lookup::EMPTY
        })]),
        choice(id(10), &[
            info("FlashOutput", &[
                Condition(|cx| cx.get("FlashControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashCompensation", &[
                Priority(0),
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| print_fraction(v)),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
        ]),
        tag(11, "FlashFocalLength", &[
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(first_number),
        ]),
        tag(12, "RepeatingFlashRate", &[
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " Hz"]),
            PrintConvInv(first_number),
        ]),
        tag(13, "RepeatingFlashCount", &[RawConv(|v, _| when(v.truthy(), v))]),
        tag(14, "FlashGNDistance", &[PrintMap(FLASH_GN_DISTANCE)]),
        tag(15, "FlashGroupAControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupAControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupAControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        tag(16, "FlashGroupBControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupBControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupBControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        choice(id(17), &[
            info("FlashGroupAOutput", &[
                Condition(|cx| cx.get("FlashGroupAControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupACompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(18), &[
            info("FlashGroupBOutput", &[
                Condition(|cx| cx.get("FlashGroupBControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupBCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        key("9.1", "FlashCommanderMode", &[Mask(0x80), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("9.2", "FlashControlMode", &[
            Mask(0x7f),
            DataMember("FlashControlMode"),
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::FlashInfo0100")
};

/// Flash information for D40, D40x, D3 and D300.
pub static FLASH_INFO0102: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[text_id("9.2"), text_id("16.1"), text_id("17.1"), text_id("17.2")],
    tags: &[
        tag(0, "FlashInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "FlashSource", &[PrintMap(&[(0, "None"), (1, "External"), (2, "Internal")])]),
        tag(6, "ExternalFlashFirmware", &[Format("int8u[2]"), PrintLookup(&FLASH_FIRMWARE)]),
        tag(8, "ExternalFlashFlags", &[PrintBits(&[
            (0, "Fired"),
            (2, "Bounce Flash"),
            (4, "Wide Flash Adapter"),
            (5, "Dome Diffuser"),
        ])]),
        choice(id(10), &[
            info("FlashOutput", &[
                Condition(|cx| cx.get("FlashControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashCompensation", &[
                Priority(0),
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| print_fraction(v)),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
        ]),
        tag(12, "FlashFocalLength", &[
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(first_number),
        ]),
        tag(13, "RepeatingFlashRate", &[
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " Hz"]),
            PrintConvInv(first_number),
        ]),
        tag(14, "RepeatingFlashCount", &[RawConv(|v, _| when(v.truthy(), v))]),
        tag(15, "FlashGNDistance", &[PrintMap(FLASH_GN_DISTANCE)]),
        choice(id(18), &[
            info("FlashGroupAOutput", &[
                Condition(|cx| cx.get("FlashGroupAControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupACompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(19), &[
            info("FlashGroupBOutput", &[
                Condition(|cx| cx.get("FlashGroupBControlMode") >= 0x60),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupBCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(20), &[
            info("FlashGroupCOutput", &[
                Condition(|cx| cx.get("FlashGroupCControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupCCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        key("16.1", "FlashGroupAControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupAControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupAControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("17.1", "FlashGroupBControlMode", &[
            Mask(0xf0),
            DataMember("FlashGroupBControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupBControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("17.2", "FlashGroupCControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupCControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupCControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("9.1", "FlashCommanderMode", &[Mask(0x80), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("9.2", "FlashControlMode", &[
            Mask(0x7f),
            DataMember("FlashControlMode"),
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::FlashInfo0102")
};

/// Flash color filter values.
pub static FLASH_COLOR_FILTER: Names = &[
    (0, "None"),
    (1, "FL-GL1 or SZ-2FL Fluorescent"),
    (2, "FL-GL2"),
    (9, "TN-A1 or SZ-2TN Incandescent"),
    (10, "TN-A2"),
    (65, "Red"),
    (66, "Blue"),
    (67, "Yellow"),
    (68, "Amber"),
    (128, "Incandescent"),
];

/// Flash information for D90 and D700 - confirmed in detail for D800 (0105)
pub static FLASH_INFO0103: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[text_id("9.2"), text_id("17.1"), text_id("18.1"), text_id("18.2")],
    tags: &[
        tag(0, "FlashInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "FlashSource", &[PrintMap(&[(0, "None"), (1, "External"), (2, "Internal")])]),
        tag(6, "ExternalFlashFirmware", &[Format("int8u[2]"), PrintLookup(&FLASH_FIRMWARE)]),
        tag(8, "ExternalFlashFlags", &[PrintBits(&[
            (0, "Fired"),
            (2, "Bounce Flash"),
            (4, "Wide Flash Adapter"),
            (5, "Dome Diffuser"),
        ])]),
        choice(id(10), &[
            info("FlashOutput", &[
                Condition(|cx| cx.get("FlashControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashCompensation", &[
                Priority(0),
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| print_fraction(v)),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
        ]),
        tag(12, "FlashFocalLength", &[
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(first_number),
        ]),
        tag(13, "RepeatingFlashRate", &[
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, " Hz"]),
            PrintConvInv(first_number),
        ]),
        tag(14, "RepeatingFlashCount", &[RawConv(|v, _| when(v.truthy() && v != 255, v))]),
        tag(15, "FlashGNDistance", &[PrintMap(FLASH_GN_DISTANCE)]),
        tag(16, "FlashColorFilter", &[PrintMap(FLASH_COLOR_FILTER)]),
        choice(id(19), &[
            info("FlashGroupAOutput", &[
                Condition(|cx| cx.get("FlashGroupAControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupACompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(20), &[
            info("FlashGroupBOutput", &[
                Condition(|cx| cx.get("FlashGroupBControlMode") >= 0x60),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupBCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(21), &[
            info("FlashGroupCOutput", &[
                Condition(|cx| cx.get("FlashGroupCControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupCCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        tag(27, "ExternalFlashCompensation", &[
            Priority(0),
            Format("int8s"),
            ValueConv(|v, _| -v / 6),
            ValueConvInv(|v, _| -6 * v),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(29, "FlashExposureComp3", &[
            Priority(0),
            Format("int8s"),
            ValueConv(|v, _| -v / 6),
            ValueConvInv(|v, _| -6 * v),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(39, "FlashExposureComp4", &[
            Priority(0),
            Format("int8s"),
            ValueConv(|v, _| -v / 6),
            ValueConvInv(|v, _| -6 * v),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        key("17.1", "FlashGroupAControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupAControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupAControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("18.1", "FlashGroupBControlMode", &[
            Mask(0xf0),
            DataMember("FlashGroupBControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupBControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("18.2", "FlashGroupCControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupCControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupCControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("9.1", "FlashCommanderMode", &[Mask(0x80), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("9.2", "FlashControlMode", &[
            Mask(0x7f),
            DataMember("FlashControlMode"),
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::FlashInfo0103")
};

/// Flash information for the D7100 (this is VERY similar to FlashInfo0107, but there are a few differences that would
/// need to be resolved if these two definitions were to be combined)
pub static FLASH_INFO0106: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[text_id("9.2"), text_id("17.1"), text_id("18.1"), text_id("18.2")],
    tags: &[
        tag(0, "FlashInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "FlashSource", &[PrintMap(&[(0, "None"), (1, "External"), (2, "Internal")])]),
        tag(6, "ExternalFlashFirmware", &[Format("int8u[2]"), PrintLookup(&FLASH_FIRMWARE)]),
        tag(8, "ExternalFlashFlags", &[PrintBits(&[
            (0, "Fired"),
            (2, "Bounce Flash"),
            (4, "Wide Flash Adapter"),
            (5, "Dome Diffuser"),
        ])]),
        tag(12, "FlashFocalLength", &[
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(first_number),
        ]),
        tag(13, "RepeatingFlashRate", &[
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, " Hz"]),
            PrintConvInv(first_number),
        ]),
        tag(14, "RepeatingFlashCount", &[RawConv(|v, _| when(v.truthy() && v != 255, v))]),
        tag(15, "FlashGNDistance", &[PrintMap(FLASH_GN_DISTANCE)]),
        tag(16, "FlashColorFilter", &[PrintMap(FLASH_COLOR_FILTER)]),
        choice(id(39), &[
            info("FlashOutput", &[
                Condition(|cx| cx.get("FlashControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashCompensation", &[
                Priority(0),
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| print_fraction(v)),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
        ]),
        choice(id(40), &[
            info("FlashGroupAOutput", &[
                Condition(|cx| cx.get("FlashGroupAControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupACompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(41), &[
            info("FlashGroupBOutput", &[
                Condition(|cx| cx.get("FlashGroupBControlMode") >= 0x60),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupBCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(42), &[
            info("FlashGroupCOutput", &[
                Condition(|cx| cx.get("FlashGroupCControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupCCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        key("17.1", "FlashGroupAControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupAControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupAControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("18.1", "FlashGroupBControlMode", &[
            Mask(0xf0),
            DataMember("FlashGroupBControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupBControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("18.2", "FlashGroupCControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupCControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupCControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("9.1", "FlashCommanderMode", &[Mask(0x80), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("9.2", "FlashControlMode", &[
            Mask(0x7f),
            DataMember("FlashControlMode"),
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::FlashInfo0106")
};

/// Flash information for the D4S/D750/D810/D5500/D7200 (0107) and D5/D500/D850/D3400 (0108)
pub static FLASH_INFO0107: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[text_id("17.1"), text_id("18.1"), text_id("18.2")],
    tags: &[
        tag(0, "FlashInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "FlashSource", &[PrintMap(&[(0, "None"), (1, "External"), (2, "Internal")])]),
        tag(6, "ExternalFlashFirmware", &[Format("int8u[2]"), PrintLookup(&FLASH_FIRMWARE)]),
        tag(10, "FlashCompensation", &[
            Priority(0),
            Format("int8s"),
            ValueConv(|v, _| -v / 6),
            ValueConvInv(|v, _| -6 * v),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(12, "FlashFocalLength", &[
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(first_number),
        ]),
        tag(13, "RepeatingFlashRate", &[
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, " Hz"]),
            PrintConvInv(first_number),
        ]),
        tag(14, "RepeatingFlashCount", &[RawConv(|v, _| when(v.truthy() && v != 255, v))]),
        tag(15, "FlashGNDistance", &[PrintMap(FLASH_GN_DISTANCE)]),
        choice(id(40), &[
            info("FlashGroupAOutput", &[
                Condition(|cx| cx.get("FlashGroupAControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupACompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(41), &[
            info("FlashGroupBOutput", &[
                Condition(|cx| cx.get("FlashGroupBControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupBCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(42), &[
            info("FlashGroupCOutput", &[
                Condition(|cx| cx.get("FlashGroupCControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupCCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -v / 6),
                ValueConvInv(|v, _| -6 * v),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        key("17.1", "FlashGroupAControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupAControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupAControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("18.1", "FlashGroupBControlMode", &[
            Mask(0xf0),
            DataMember("FlashGroupBControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupBControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("18.2", "FlashGroupCControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupCControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupCControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("8.1", "ExternalFlashZoomOverride", &[Mask(0x80), PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("8.2", "ExternalFlashStatus", &[
            Mask(0x1),
            PrintMap(&[(0, "Flash Not Attached"), (1, "Flash Attached")]),
        ]),
        key("9.1", "ExternalFlashReadyState", &[Mask(0x7), PrintMap(&[(0, "n/a"), (1, "Ready"), (6, "Not Ready")])]),
    ],
    ..TableDef::binary_rw("Nikon::FlashInfo0107")
};

/// Flash information for the Z7II (likey similar to FlashInfo010 and FlashInfo0108 with addition of support for radio
/// controlled units such as the SB-5000?
pub static FLASH_INFO0300: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[text_id("9.2"), text_id("17.1"), text_id("18.1"), text_id("18.2")],
    tags: &[
        tag(0, "FlashInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "FlashSource", &[PrintMap(&[(0, "None"), (1, "External"), (2, "Internal")])]),
        tag(6, "ExternalFlashFirmware", &[Format("int8u[2]"), PrintLookup(&FLASH_FIRMWARE)]),
        tag(8, "ExternalFlashFlags", &[PrintBits(&[
            (0, "Flash Ready"),
            (2, "Bounce Flash"),
            (4, "Wide Flash Adapter"),
            (7, "Zoom Override"),
        ])]),
        tag(10, "FlashCompensation", &[
            Condition(|cx| cx.get("FlashControlMode") == 0x01 || cx.get("FlashControlMode") == 0x02),
            Priority(0),
            Format("int8s"),
            ValueConv(|v, _| -v / 6),
            ValueConvInv(|v, _| -6 * v),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(13, "RepeatingFlashRate", &[
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, " Hz"]),
            PrintConvInv(first_number),
        ]),
        tag(14, "RepeatingFlashCount", &[RawConv(|v, _| when(v.truthy() && v != 255, v))]),
        tag(15, "FlashGNDistance", &[PrintMap(FLASH_GN_DISTANCE)]),
        tag(16, "FlashColorFilter", &[PrintMap(FLASH_COLOR_FILTER)]),
        tag(33, "FlashOutput", &[
            Condition(|cx| cx.get("FlashControlMode") >= 0x06),
            ValueConv(|v, _| pow(2, -v / 6)),
            ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(37, "FlashIlluminationPattern", &[PrintMap(&[(0, "Standard"), (1, "Center-weighted"), (2, "Even")])]),
        tag(38, "FlashFocalLength", &[
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(first_number),
        ]),
        choice(id(40), &[
            info("FlashGroupAOutput", &[
                Condition(|cx| cx.get("FlashGroupAControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupACompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -(v - 2) / 6),
                ValueConvInv(|v, _| -6 * v + 2),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(41), &[
            info("FlashGroupBOutput", &[
                Condition(|cx| cx.get("FlashGroupBControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupBCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -(v - 2) / 6),
                ValueConvInv(|v, _| -6 * v + 2),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(42), &[
            info("FlashGroupCOutput", &[
                Condition(|cx| cx.get("FlashGroupCControlMode") >= 0x06),
                ValueConv(|v, _| pow(2, -v / 6)),
                ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
                PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.0f%%", v * 100) }),
                PrintConvInv(flash_output_print_inv),
            ]),
            info("FlashGroupCCompensation", &[
                Format("int8s"),
                ValueConv(|v, _| -(v - 2) / 6),
                ValueConvInv(|v, _| -6 * v + 2),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        key("17.1", "FlashGroupAControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupAControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupAControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("18.1", "FlashGroupBControlMode", &[
            Mask(0xf0),
            DataMember("FlashGroupBControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupBControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("18.2", "FlashGroupCControlMode", &[
            Mask(0xf),
            DataMember("FlashGroupCControlMode"),
            RawConv(|v, cx| cx.keep("FlashGroupCControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
        key("9.1", "FlashCommanderMode", &[Mask(0x80), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("9.2", "FlashControlMode", &[
            Mask(0x7f),
            DataMember("FlashControlMode"),
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::FlashInfo0300")
};

/// Unknown Flash information.
pub static FLASH_INFO_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "FlashInfoVersion", &[Format("string[4]"), NotWritable])],
    ..TableDef::binary_rw("Nikon::FlashInfoUnknown")
};

pub static GEM: TableDef = TableDef {
    groups: ["MakerNotes", "NikonScan", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "DigitalGEM", &[
        ValueConv(|v, _| if v < 95 { v / 20 - 1 } else { 4.into() }),
        ValueConvInv(|v, _| if v == 4 { 95.into() } else { int((v + 1) * 20) }),
    ])],
    ..TableDef::binary_rw("Nikon::GEM")
};

/// HDR information.
pub static HDR_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "HDRInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "HDR", &[PrintMap(&[(0, "Off"), (1, "On (normal)"), (48, "Auto")])]),
        tag(5, "HDRLevel", &[PrintMap(&[(0, "Auto"), (1, "1 EV"), (2, "2 EV"), (3, "3 EV"), (255, "n/a")])]),
        tag(6, "HDRSmoothing", &[PrintMap(&[
            (0, "Off"),
            (1, "Normal"),
            (2, "Low"),
            (3, "High"),
            (48, "Auto"),
            (255, "n/a"),
        ])]),
        tag(7, "HDRLevel2", &[PrintMap(&[(0, "Auto"), (1, "1 EV"), (2, "2 EV"), (3, "3 EV"), (255, "n/a")])]),
    ],
    ..TableDef::binary_rw("Nikon::HDRInfo")
};

pub static HDR_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "HDRInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "HDR", &[PrintMap(&[(0, "Off"), (1, "On (normal)")])]),
        tag(5, "HDRLevel", &[PrintMap(&[
            (0, "n/a"),
            (1, "Normal"),
            (2, "Low"),
            (3, "High"),
            (4, "High+"),
            (5, "Auto"),
        ])]),
    ],
    ..TableDef::binary_rw("Nikon::HDRInfo2")
};

pub static ISO_AUTO_INFO_D810: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(4, "ISOAutoShutterTime", &[
            Mask(0x3f),
            PrintMap(&[
                (0, "1/4000 s"),
                (1, "1/3200 s"),
                (2, "1/2500 s"),
                (3, "1/2000 s"),
                (4, "1/1600 s"),
                (5, "1/1250 s"),
                (6, "1/1000 s"),
                (7, "1/800 s"),
                (8, "1/640 s"),
                (9, "1/500 s"),
                (10, "1/400 s"),
                (11, "1/320 s"),
                (12, "1/250 s"),
                (13, "1/200 s"),
                (14, "1/160 s"),
                (15, "1/125 s"),
                (16, "1/100 s"),
                (17, "1/80 s"),
                (18, "1/60 s"),
                (19, "1/50 s"),
                (20, "1/40 s"),
                (21, "1/30 s"),
                (22, "1/15 s"),
                (23, "1/8 s"),
                (24, "1/4 s"),
                (25, "1/2 s"),
                (26, "1 s"),
                (27, "2 s"),
                (28, "4 s"),
                (29, "8 s"),
                (30, "15 s"),
                (31, "30 s"),
                (32, "Auto (Slowest)"),
                (33, "Auto (Slower)"),
                (34, "Auto"),
                (35, "Auto (Faster)"),
                (36, "Auto (Fastest)"),
            ]),
        ]),
        tag(5, "ISOAutoHiLimit", &[
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0x24, "ISO 200"),
                (0x26, "ISO 250"),
                (0x27, "ISO 280"),
                (0x28, "ISO 320"),
                (0x2a, "ISO 400"),
                (0x2c, "ISO 500"),
                (0x2d, "ISO 560"),
                (0x2e, "ISO 640"),
                (0x30, "ISO 800"),
                (0x32, "ISO 1000"),
                (0x33, "ISO 1100"),
                (0x34, "ISO 1250"),
                (0x36, "ISO 1600"),
                (0x38, "ISO 2000"),
                (0x39, "ISO 2200"),
                (0x3a, "ISO 2500"),
                (0x3c, "ISO 3200"),
                (0x3e, "ISO 4000"),
                (0x3f, "ISO 4500"),
                (0x40, "ISO 5000"),
                (0x42, "ISO 6400"),
                (0x44, "ISO 8000"),
                (0x45, "ISO 9000"),
                (0x46, "ISO 10000"),
                (0x48, "ISO 12800"),
                (0x4a, "ISO 16000"),
                (0x4b, "ISO 18000"),
                (0x4c, "ISO 20000"),
                (0x4e, "ISO 25600"),
                (0x50, "ISO 32000"),
                (0x51, "ISO 36000"),
                (0x52, "ISO 40000"),
                (0x54, "ISO 51200"),
                (0x56, "ISO Hi 0.3"),
                (0x57, "ISO Hi 0.5"),
                (0x58, "ISO Hi 0.7"),
                (0x5a, "ISO Hi 1.0"),
                (0x60, "ISO Hi 2.0"),
                (0x66, "ISO Hi 3.0"),
                (0x6c, "ISO Hi 4.0"),
                (0x72, "ISO Hi 5.0"),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::ISOAutoInfoD810")
};

/// ISO information.
pub static ISO_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "ISO", &[
            Priority(0),
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ISOExpansion", &[
            Format("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Off"),
                (0x101, "Hi 0.3"),
                (0x102, "Hi 0.5"),
                (0x103, "Hi 0.7"),
                (0x104, "Hi 1.0"),
                (0x105, "Hi 1.3"),
                (0x106, "Hi 1.5"),
                (0x107, "Hi 1.7"),
                (0x108, "Hi 2.0"),
                (0x109, "Hi 2.3"),
                (0x10a, "Hi 2.5"),
                (0x10b, "Hi 2.7"),
                (0x10c, "Hi 3.0"),
                (0x10d, "Hi 3.3"),
                (0x10e, "Hi 3.5"),
                (0x10f, "Hi 3.7"),
                (0x110, "Hi 4.0"),
                (0x111, "Hi 4.3"),
                (0x112, "Hi 4.5"),
                (0x113, "Hi 4.7"),
                (0x114, "Hi 5.0"),
                (0x201, "Lo 0.3"),
                (0x202, "Lo 0.5"),
                (0x203, "Lo 0.7"),
                (0x204, "Lo 1.0"),
            ]),
        ]),
        tag(6, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(10, "ISOExpansion2", &[
            Format("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Off"),
                (0x101, "Hi 0.3"),
                (0x102, "Hi 0.5"),
                (0x103, "Hi 0.7"),
                (0x104, "Hi 1.0"),
                (0x105, "Hi 1.3"),
                (0x106, "Hi 1.5"),
                (0x107, "Hi 1.7"),
                (0x108, "Hi 2.0"),
                (0x201, "Lo 0.3"),
                (0x202, "Lo 0.5"),
                (0x203, "Lo 0.7"),
                (0x204, "Lo 1.0"),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::ISOInfo")
};

pub static FLASH_GROUP_OPTIONS_MODE: Names = &[(0, "TTL"), (1, "Manual"), (2, "Auto"), (3, "Off")];

pub static INTERVAL_INFO_D6: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(380), id(384), id(532), id(556)],
    tags: &[
        tag(380, "Intervals", &[
            Condition(|cx| cx.get("IntervalShooting") > 0),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingIntervals", v)),
        ]),
        tag(384, "ShotsPerInterval", &[
            Condition(|cx| cx.get("IntervalShooting") > 0),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingShotsPerInterval", v)),
        ]),
        tag(388, "IntervalExposureSmoothing", &[
            Condition(|cx| cx.get("IntervalShooting") > 0),
            Format("int8u"),
            PrintMap(OFF_ON),
        ]),
        tag(390, "IntervalPriority", &[
            Condition(|cx| cx.get("IntervalShooting") > 0),
            Format("int8u"),
            PrintMap(OFF_ON),
        ]),
        tag(424, "FocusShiftNumberShots", &[]),
        tag(428, "FocusShiftStepWidth", &[]),
        tag(432, "FocusShiftInterval", &[PrintConv(|v, _| {
            if v == 1 { "1 Second".into() } else { sprintf!("%.0f Seconds", v) }
        })]),
        tag(436, "FocusShiftExposureLock", &[PrintMap(OFF_ON)]),
        tag(526, "DiffractionCompensation", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(532, "FlashControlMode", &[
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(&[
                (0, "TTL"),
                (1, "Auto External Flash"),
                (2, "GN (distance priority)"),
                (3, "Manual"),
                (4, "Repeating Flash"),
            ]),
        ]),
        tag(538, "FlashGNDistance", &[
            Condition(|cx| cx.get("FlashControlMode") == 2),
            Unknown,
            ValueConv(|v, _| v + 3),
            PrintMap(FLASH_GN_DISTANCE),
        ]),
        tag(542, "FlashOutput", &[
            Condition(|cx| cx.get("FlashControlMode") >= 3),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(552, "FlashRemoteControl", &[
            Unknown,
            PrintMap(&[(0, "Group"), (1, "Quick Wireless"), (2, "Remote Repeating")]),
        ]),
        tag(556, "FlashMasterControlMode", &[
            RawConv(|v, cx| cx.keep("FlashGroupOptionsMasterMode", v)),
            PrintMap(FLASH_GROUP_OPTIONS_MODE),
        ]),
        tag(558, "FlashMasterCompensation", &[
            Condition(|cx| cx.get("FlashGroupOptionsMasterMode") != 3),
            Unknown,
            Format("int8s"),
            ValueConv(|v, _| v / 6),
            ValueConvInv(|v, _| 6 * v),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(562, "FlashMasterOutput", &[
            Condition(|cx| cx.get("FlashGroupOptionsMasterMode") == 1),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(564, "FlashWirelessOption", &[Unknown, PrintMap(&[(0, "Optical AWL"), (1, "Off")])]),
        tag(714, "MovieType", &[Unknown, PrintMap(&[(0, "MOV"), (1, "MP4")])]),
    ],
    ..TableDef::binary_rw("Nikon::IntervalInfoD6")
};

pub static IMAGE_AREA_D6: Names = &[
    (0, "FX (36x24)"),
    (1, "DX (24x16)"),
    (2, "5:4 (30x24)"),
    (3, "1.2x (30x20)"),
    (4, "1:1 (24x24)"),
    (6, "16:9"),
];

pub static INTERVAL_INFO_Z7II: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(36), id(40)],
    tags: &[
        tag(36, "IntervalShooting", &[
            Format("int16u"),
            RawConv(|v, cx| cx.keep("IntervalShooting", v)),
            PrintConv(interval_shooting_print),
        ]),
        tag(40, "IntervalFrame", &[
            Condition(|cx| cx.get("IntervalShooting") > 0),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("IntervalFrame", v)),
        ]),
        tag(43, "ImageArea", &[PrintMap(IMAGE_AREA_D6)]),
    ],
    ..TableDef::binary_rw("Nikon::IntervalInfoZ7II")
};

pub static JPG_INFO_D500: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(36, "JPGCompression", &[Mask(0x1), PrintMap(&[(0, "Size Priority"), (1, "Optimal Quality")])])],
    ..TableDef::binary_rw("Nikon::JPGInfoD500")
};

/// Version 100 Nikon lens data.
pub static LENS_DATA00: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensDataVersion", &[Format("undef[4]"), NotWritable]),
        tag(6, "LensIDNumber", &[]),
        tag(7, "LensFStops", &[
            ValueConv(|v, _| v / 12),
            ValueConvInv(|v, _| v * 12),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(8, "MinFocalLength", &[
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(9, "MaxFocalLength", &[
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(10, "MaxApertureAtMinFocal", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(11, "MaxApertureAtMaxFocal", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(12, "MCUVersion", &[]),
    ],
    ..TableDef::binary_rw("Nikon::LensData00")
};

/// Nikon lens data (note: needs decrypting if LensDataVersion is 020x)
pub static LENS_DATA01: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensDataVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "ExitPupilPosition", &[
            ValueConv(|v, _| if v.truthy() { 2048 / v } else { v.clone() }),
            ValueConvInv(|v, _| if v.truthy() { 2048 / v } else { v.clone() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(5, "AFAperture", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(8, "FocusPosition", &[PrintConv(|v, _| sprintf!("0x%02x", v)), PrintConvInv(|v, _| v.clone())]),
        tag(9, "FocusDistance", &[
            ValueConv(|v, _| 0.01 * pow(10, v / 40)),
            ValueConvInv(|v, _| if v > 0 { 40 * ln(v * 100) / LN_10 } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.2f m", v) } else { "inf".into() }),
            PrintConvInv(focus_distance_print_inv),
        ]),
        tag(10, "FocalLength", &[
            Priority(0),
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(11, "LensIDNumber", &[]),
        tag(12, "LensFStops", &[
            ValueConv(|v, _| v / 12),
            ValueConvInv(|v, _| v * 12),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(13, "MinFocalLength", &[
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(14, "MaxFocalLength", &[
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(15, "MaxApertureAtMinFocal", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(16, "MaxApertureAtMaxFocal", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(17, "MCUVersion", &[]),
        tag(18, "EffectiveMaxAperture", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::LensData01")
};

/// Nikon lens data (note: needs decrypting)
pub static LENS_DATA0204: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensDataVersion", &[Format("string[4]"), NotWritable]),
        tag(4, "ExitPupilPosition", &[
            ValueConv(|v, _| if v.truthy() { 2048 / v } else { v.clone() }),
            ValueConvInv(|v, _| if v.truthy() { 2048 / v } else { v.clone() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(5, "AFAperture", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(8, "FocusPosition", &[PrintConv(|v, _| sprintf!("0x%02x", v)), PrintConvInv(|v, _| v.clone())]),
        tag(10, "FocusDistance", &[
            ValueConv(|v, _| 0.01 * pow(10, v / 40)),
            ValueConvInv(|v, _| if v > 0 { 40 * ln(v * 100) / LN_10 } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.2f m", v) } else { "inf".into() }),
            PrintConvInv(focus_distance_print_inv),
        ]),
        tag(11, "FocalLength", &[
            Priority(0),
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(12, "LensIDNumber", &[]),
        tag(13, "LensFStops", &[
            ValueConv(|v, _| v / 12),
            ValueConvInv(|v, _| v * 12),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(14, "MinFocalLength", &[
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(15, "MaxFocalLength", &[
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(16, "MaxApertureAtMinFocal", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(17, "MaxApertureAtMaxFocal", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(18, "MCUVersion", &[]),
        tag(19, "EffectiveMaxAperture", &[
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::LensData0204")
};

/// Nikon lens data version 0400 (note: needs decrypting)
pub static LENS_DATA0400: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensDataVersion", &[Format("string[4]"), NotWritable]),
        tag(394, "LensModel", &[Format("string[64]")]),
    ],
    ..TableDef::binary_rw("Nikon::LensData0400")
};

/// Nikon lens data version 0402 (note: needs decrypting)
pub static LENS_DATA0402: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensDataVersion", &[Format("string[4]"), NotWritable]),
        tag(395, "LensModel", &[Format("string[64]")]),
    ],
    ..TableDef::binary_rw("Nikon::LensData0402")
};

/// Nikon lens data version 0403 (note: needs decrypting)
pub static LENS_DATA0403: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensDataVersion", &[Format("string[4]"), NotWritable]),
        tag(684, "LensModel", &[Format("string[64]")]),
    ],
    ..TableDef::binary_rw("Nikon::LensData0403")
};

/// Nikon Z lens data (note: needs decrypting)
pub static LENS_DATA0800: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(3), id(47), id(48), id(76), id(86), id(88)],
    tags: &[
        tag(0, "LensDataVersion", &[Format("string[4]"), NotWritable]),
        tag(3, "OldLensData", &[
            Format("undef[17]"),
            RawConv(|v, cx| {
                if !re!(r"(?s)^.\x00+$").is_match(v) {
                    cx.set("OldLensData", 1);
                }
                Undef
            }),
        ]),
        tag(4, "ExitPupilPosition", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| if v.truthy() { 2048 / v } else { v.clone() }),
            ValueConvInv(|v, _| if v.truthy() { 2048 / v } else { v.clone() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(5, "AFAperture", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(11, "FocusDistance", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| 0.01 * pow(10, v / 40)),
            ValueConvInv(|v, _| if v > 0 { 40 * ln(v * 100) / LN_10 } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.2f m", v) } else { "inf".into() }),
            PrintConvInv(focus_distance_print_inv),
        ]),
        tag(12, "FocalLength", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            Priority(0),
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(13, "LensIDNumber", &[Condition(|cx| cx.get("OldLensData").truthy())]),
        tag(14, "LensFStops", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| v / 12),
            ValueConvInv(|v, _| v * 12),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(15, "MinFocalLength", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(16, "MaxFocalLength", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| 5 * pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v / 5) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(17, "MaxApertureAtMinFocal", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(18, "MaxApertureAtMaxFocal", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(19, "MCUVersion", &[Condition(|cx| cx.get("OldLensData").truthy())]),
        tag(20, "EffectiveMaxAperture", &[
            Condition(|cx| cx.get("OldLensData").truthy()),
            ValueConv(|v, _| pow(2, v / 24)),
            ValueConvInv(|v, _| if v > 0 { 24 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(47, "NewLensData", &[
            Format("undef[17]"),
            RawConv(|v, cx| {
                if !re!(r"(?s)^.\x00+$").is_match(v) {
                    cx.set("NewLensData", 1);
                }
                Undef
            }),
        ]),
        tag(48, "LensID", &[
            Condition(|cx| cx.get("NewLensData").truthy()),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("LensID", v)),
            PrintMap(&[
                (1, "Nikkor Z 24-70mm f/4 S"),
                (2, "Nikkor Z 14-30mm f/4 S"),
                (4, "Nikkor Z 35mm f/1.8 S"),
                (8, "Nikkor Z 58mm f/0.95 S Noct"),
                (9, "Nikkor Z 50mm f/1.8 S"),
                (11, "Nikkor Z DX 16-50mm f/3.5-6.3 VR"),
                (12, "Nikkor Z DX 50-250mm f/4.5-6.3 VR"),
                (13, "Nikkor Z 24-70mm f/2.8 S"),
                (14, "Nikkor Z 85mm f/1.8 S"),
                (15, "Nikkor Z 24mm f/1.8 S"),
                (16, "Nikkor Z 70-200mm f/2.8 VR S"),
                (17, "Nikkor Z 20mm f/1.8 S"),
                (18, "Nikkor Z 24-200mm f/4-6.3 VR"),
                (21, "Nikkor Z 50mm f/1.2 S"),
                (22, "Nikkor Z 24-50mm f/4-6.3"),
                (23, "Nikkor Z 14-24mm f/2.8 S"),
                (24, "Nikkor Z MC 105mm f/2.8 VR S"),
                (25, "Nikkor Z 40mm f/2"),
                (26, "Nikkor Z DX 18-140mm f/3.5-6.3 VR"),
                (27, "Nikkor Z MC 50mm f/2.8"),
                (28, "Nikkor Z 100-400mm f/4.5-5.6 VR S"),
                (29, "Nikkor Z 28mm f/2.8"),
                (30, "Nikkor Z 400mm f/2.8 TC VR S"),
                (31, "Nikkor Z 24-120mm f/4 S"),
                (32, "Nikkor Z 800mm f/6.3 VR S"),
                (35, "Nikkor Z 28-75mm f/2.8"),
                (36, "Nikkor Z 400mm f/4.5 VR S"),
                (37, "Nikkor Z 600mm f/4 TC VR S"),
                (38, "Nikkor Z 85mm f/1.2 S"),
                (39, "Nikkor Z 17-28mm f/2.8"),
                (40, "Nikkor Z 26mm f/2.8"),
                (41, "Nikkor Z DX 12-28mm f/3.5-5.6 PZ VR"),
                (42, "Nikkor Z 180-600mm f/5.6-6.3 VR"),
                (43, "Nikkor Z DX 24mm f/1.7"),
                (44, "Nikkor Z 70-180mm f/2.8"),
                (45, "Nikkor Z 600mm f/6.3 VR S"),
                (46, "Nikkor Z 135mm f/1.8 S Plena"),
                (47, "Nikkor Z 35mm f/1.2 S"),
                (48, "Nikkor Z 28-400mm f/4-8 VR"),
                (49, "Nikkor Z 28-135mm f/4 PZ"),
                (50, "Nikkor Z 24-70mm f/2.8 S II"),
                (51, "Nikkor Z 35mm f/1.4"),
                (52, "Nikkor Z 50mm f/1.4"),
                (54, "Nikkor Z 70-200mm f/2.8 VR S II"),
                (57, "Nikkor Z 24-105mm f/4-7.1"),
                (58, "Nikkor Z 120-300mm f/2.8 TC VR S"),
                (2305, "Laowa FFII 10mm F2.8 C&D Dreamer"),
                (32768, "Nikkor Z 400mm f/2.8 TC VR S TC-1.4x"),
                (32769, "Nikkor Z 600mm f/4 TC VR S TC-1.4x"),
                (32770, "Nikkor Z 120-300mm f/2.8 TC VR S TC-1.4x"),
            ]),
        ]),
        tag(52, "LensFirmwareVersion", &[
            Condition(|cx| cx.get("LensID").truthy() && cx.get("LensID") != 0),
            Format("int16u"),
            PrintConv(|v, _| {
                let version = int(v / 256);
                let release = int((v - 256 * &version) / 16);
                let modification = v - (256 * &version + 16 * &release);
                sprintf!("%.0f.%.0f.%.0f", version, release, modification)
            }),
        ]),
        tag(54, "MaxAperture", &[
            Condition(|cx| cx.get("NewLensData").truthy()),
            Priority(0),
            Format("int16u"),
            ValueConv(|v, _| pow(2, v / 384 - 1)),
            ValueConvInv(|v, _| 384 * (ln(v) / LN_2 + 1)),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(56, "FNumber", &[
            Condition(|cx| cx.get("NewLensData").truthy()),
            Priority(0),
            Format("int16u"),
            ValueConv(|v, _| pow(2, v / 384 - 1)),
            ValueConvInv(|v, _| 384 * (ln(v) / LN_2 + 1)),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(60, "FocalLength", &[
            Condition(|cx| cx.get("NewLensData").truthy()),
            Priority(0),
            Format("int16u"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(76, "FocusDistanceRangeWidth", &[
            Condition(|cx| cx.get("LensID").truthy() && cx.get("LensID") != 0 && cx.get("FocusMode") != "Manual"),
            Unknown,
            Format("int8u"),
            RawConv(|v, cx| cx.keep("FocusDistanceRangeWidth", v)),
        ]),
        tag(78, "FocusDistance", &[
            Condition(|cx| cx.get("LensID").truthy() && cx.get("LensID") != 0),
            Format("int16u"),
            RawConv(|v, _| v / 256),
            ValueConv(|v, _| pow(2, (v - 80) / 12)),
            ValueConvInv(|_, _| {
                // (this has a mistake in ExifTool, so this tag can't be written)
                fail("syntax error")
            }),
            PrintConv(|v, cx| {
                if cx.get("FocusStepsFromInfinity").is_defined() && cx.get("FocusStepsFromInfinity") == "0" {
                    "Inf".into()
                } else if v < 100 {
                    if v < 10 {
                        if v < 1 {
                            if v < 0.35 { sprintf!("%.4f m", v) } else { sprintf!("%.3f m", v) }
                        } else {
                            sprintf!("%.2f m", v)
                        }
                    } else {
                        sprintf!("%.1f m", v)
                    }
                } else {
                    sprintf!("%.0f m", v)
                }
            }),
        ]),
        tag(86, "LensDriveEnd", &[
            Condition(|cx| cx.get("LensID").truthy() && cx.get("LensID") != 0 && cx.get("FocusMode") != "Manual"),
            Unknown,
            Format("int8u"),
            RawConv(|v, cx| {
                if !(cx.get("FocusDistanceRangeWidth").is_defined() && !cx.get("FocusDistanceRangeWidth").truthy()) {
                    if v == 0 { cx.keep("LensDriveEnd", "No") } else { cx.keep("LensDriveEnd", "CFD") }
                } else {
                    cx.keep("LensDriveEnd", "Inf")
                }
            }),
        ]),
        tag(88, "FocusStepsFromInfinity", &[
            Condition(|cx| cx.get("LensID").truthy() && cx.get("LensID") != 0),
            Unknown,
            Format("int8u"),
            RawConv(|v, cx| cx.keep("FocusStepsFromInfinity", v)),
        ]),
        tag(90, "LensPositionAbsolute", &[
            Condition(|cx| cx.get("LensID").truthy() && cx.get("LensID") != 0),
            Format("int32s"),
        ]),
        tag(95, "LensMountType", &[Format("int8u"), Mask(0x1), PrintMap(&[(0, "Z-mount"), (1, "F-mount")])]),
    ],
    ..TableDef::binary_rw("Nikon::LensData0800")
};

/// Unknown Nikon lens data (note: data may need decrypting after byte 4)
pub static LENS_DATA_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[tag(0, "LensDataVersion", &[Format("string[4]")])],
    ..TableDef::binary("Nikon::LensDataUnknown")
};

/// Location information.
pub static LOCATION_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Location"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(4)],
    tags: &[
        tag(0, "LocationInfoVersion", &[Format("undef[4]")]),
        tag(4, "TextEncoding", &[
            DataMember("TextEncoding"),
            RawConv(|v, cx| {
                if v.truthy() {
                    cx.set("TextEncoding", NIKON_TEXT_ENCODING.look_up(v));
                }
                v.clone()
            }),
            PrintMap(NIKON_TEXT_ENCODING),
        ]),
        tag(5, "CountryCode", &[
            Format("undef[3]"),
            ValueConv(|v, _| re!(r"(?s)\x00.*").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(8, "POILevel", &[]),
        tag(9, "Location", &[
            Format("undef[70]"),
            RawConv(|v, cx| {
                if cx.get("TextEncoding").truthy() {
                    cx.decode_order(v, cx.get("TextEncoding"), "MM")
                } else {
                    v.clone()
                }
            }),
            RawConvInv(|v, cx| {
                if cx.get("TextEncoding").truthy() {
                    cx.encode_order(v, cx.get("TextEncoding"), "MM")
                } else {
                    v.clone()
                }
            }),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::LocationInfo")
};

/// Tags in Nikon QuickTime videos (similar information in Kodak,Minolta,Nikon,Olympus,Pentax and Sanyo videos)
pub static MOV: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(0, "Make", &[Format("string[24]")]),
        tag(24, "Model", &[Description("Camera Model Name"), Format("string[8]")]),
        tag(38, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| if v.truthy() { 10 / v } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(42, "FNumber", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(50, "ExposureCompensation", &[Format("rational64s"), PrintConv(|v, _| print_fraction(v))]),
        tag(68, "WhiteBalance", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Auto"),
                (1, "Daylight"),
                (2, "Shade"),
                (3, "Fluorescent"),
                (4, "Tungsten"),
                (5, "Manual"),
            ]),
        ]),
        tag(72, "FocalLength", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        tag(175, "Software", &[Format("string[16]")]),
        tag(223, "ISO", &[Format("int16u"), RawConv(|v, _| unless(v < 50, v))]),
    ],
    ..TableDef::binary("Nikon::MOV")
};

pub static CROP_HI_SPEED: Lookup = Lookup {
    numbers: &[
        (0, "Off"),
        (1, "1.3x Crop"),
        (2, "DX Crop"),
        (3, "5:4 Crop"),
        (4, "3:2 Crop"),
        (6, "16:9 Crop"),
        (8, "2.7x Crop"),
        (9, "DX Movie 16:9 Crop"),
        (10, "1.3x Movie Crop"),
        (11, "FX Uncropped"),
        (12, "DX Uncropped"),
        (13, "2.8x Movie Crop"),
        (14, "1.4x Movie Crop"),
        (15, "1.5x Movie Crop"),
        (17, "FX 1:1 Crop"),
        (18, "DX 1:1 Crop"),
    ],
    other: Some(crop_hi_speed),
    ..Lookup::EMPTY
};

pub static NEF_COMPRESSION: Names = &[
    (1, "Lossy (type 1)"),
    (2, "Uncompressed"),
    (3, "Lossless"),
    (4, "Lossy (type 2)"),
    (5, "Striped packed 12 bits"),
    (6, "Uncompressed (reduced to 12 bit)"),
    (7, "Unpacked 12 bits"),
    (8, "Small"),
    (9, "Packed 12 bits"),
    (10, "Packed 14 bits"),
    (13, "High Efficiency"),
    (14, "High Efficiency*"),
];

pub static RETOUCH_VALUES: Names = &[
    (0, "None"),
    (3, "B & W"),
    (4, "Sepia"),
    (5, "Trim"),
    (6, "Small Picture"),
    (7, "D-Lighting"),
    (8, "Red Eye"),
    (9, "Cyanotype"),
    (10, "Sky Light"),
    (11, "Warm Tone"),
    (12, "Color Custom"),
    (13, "Image Overlay"),
    (14, "Red Intensifier"),
    (15, "Green Intensifier"),
    (16, "Blue Intensifier"),
    (17, "Cross Screen"),
    (18, "Quick Retouch"),
    (19, "NEF Processing"),
    (23, "Distortion Control"),
    (25, "Fisheye"),
    (26, "Straighten"),
    (29, "Perspective Control"),
    (30, "Color Outline"),
    (31, "Soft Filter"),
    (32, "Resize"),
    (33, "Miniature Effect"),
    (34, "Skin Softening"),
    (35, "Selected Frame"),
    (37, "Color Sketch"),
    (38, "Selective Color"),
    (39, "Glamour"),
    (40, "Drawing"),
    (44, "Pop"),
    (45, "Toy Camera Effect 1"),
    (46, "Toy Camera Effect 2"),
    (47, "Cross Process (red)"),
    (48, "Cross Process (blue)"),
    (49, "Cross Process (green)"),
    (50, "Cross Process (yellow)"),
    (51, "Super Vivid"),
    (52, "High-contrast Monochrome"),
    (53, "High Key"),
    (54, "Low Key"),
];

/// Nikon maker note tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon),
    write: Some(write_nikon),
    check: Some(check_exif),
    writable: "1",
    print_conv: Some(|v, cx| format_string(cx, v)),
    tags: &[
        tag(0x0001, "MakerNoteVersion", &[
            Count(4),
            Writable("undef"),
            ValueConv(|v, _| {
                let mut t = v.clone();
                if re!(r"^[\x00-\x09]").is_match(&t) {
                    t = unpack("CCCC", &t).join("");
                }
                t
            }),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(|v, _| {
                let t = re!(r"^(\d{2})").replace(v, "$1.");
                re!("^0").replace(&t, "")
            }),
            PrintConvInv(|v, _| {
                let t = re!(r"\.").replace(v, "");
                cat!["0", t]
            }),
        ]),
        tag(0x0002, "ISO", &[
            Group2("Image"),
            Priority(0),
            Count(2),
            Writable("int16u"),
            RawConv(|v, _| unless(v == "\0\0\0\0", v)),
            PrintConv(|v, _| {
                let t = re!("^0 ").replace(v, "");
                re!(r"^1 (\d+)").replace(&t, "Hi $1")
            }),
            PrintConvInv(|v, _| {
                if re!(r"^\d+").is_match(v) {
                    cat!["0 ", v]
                } else if let Some(t) = re!("(?i)Hi ?").changed(v, "") {
                    cat!["1 ", t]
                } else {
                    v.clone()
                }
            }),
        ]),
        tag(0x0003, "ColorMode", &[Writable("string")]),
        tag(0x0004, "Quality", &[Writable("string")]),
        tag(0x0005, "WhiteBalance", &[Writable("string")]),
        tag(0x0006, "Sharpness", &[Writable("string")]),
        tag(0x0007, "FocusMode", &[Writable("string"), RawConv(|v, cx| cx.keep("FocusMode", v))]),
        tag(0x0008, "FlashSetting", &[Writable("string")]),
        tag(0x0009, "FlashType", &[Writable("string")]),
        tag(0x000b, "WhiteBalanceFineTune", &[Count(-1), Writable("int16s")]),
        tag(0x000c, "WB_RBLevels", &[Count(4), Writable("rational64u")]),
        tag(0x000d, "ProgramShift", &[
            Count(4),
            Writable("undef"),
            ValueConv(program_shift_value),
            ValueConvInv(|v, _| exposure_steps(v, 6, "\0")),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x000e, "ExposureDifference", &[
            Count(4),
            Writable("undef"),
            ValueConv(program_shift_value),
            ValueConvInv(|v, _| exposure_steps(v, 12, "\0")),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x000f, "ISOSelection", &[Writable("string")]),
        tag(0x0010, "DataDump", &[Binary, NotWritable]),
        tag(0x0011, "PreviewIFD", &[
            Group1("PreviewIFD"),
            Group2("Image"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&PREVIEW_IFD) }),
            SubIfd(1),
        ]),
        tag(0x0012, "FlashExposureComp", &[
            Description("Flash Exposure Compensation"),
            Count(4),
            Writable("undef"),
            ValueConv(program_shift_value),
            ValueConvInv(|v, _| exposure_steps(v, 6, "\0")),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x0013, "ISOSetting", &[
            Count(2),
            Writable("int16u"),
            PrintConv(|v, _| re!("^0 ").replace(v, "")),
            PrintConvInv(|v, _| cat!["0 ", v]),
        ]),
        choice(id(0x0014), &[
            info("ColorBalanceA", &[
                DataCondition(|cx| cx.format == "undef" && cx.count == 2560),
                SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&COLOR_BALANCE_A) }),
            ]),
            info("NRWData", &[StartsWith(b"NRW 0100"), SubTable(&COLOR_BALANCE_B), Drop(1)]),
            info("NRWData", &[StartsWith(b"NRW "), SubTable(&COLOR_BALANCE_C), Drop(1)]),
        ]),
        tag(0x0016, "ImageBoundary", &[Count(4), Writable("int16u")]),
        tag(0x0017, "ExternalFlashExposureComp", &[
            Count(4),
            Writable("undef"),
            ValueConv(program_shift_value),
            ValueConvInv(|v, _| exposure_steps(v, 6, "\0")),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x0018, "FlashExposureBracketValue", &[
            Count(4),
            Writable("undef"),
            ValueConv(program_shift_value),
            ValueConvInv(|v, _| exposure_steps(v, 6, "\0")),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0019, "ExposureBracketValue", &[
            Writable("rational64s"),
            PrintConv(|v, _| if v.contains("undef") { "n/a".into() } else { print_fraction(v) }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x001a, "ImageProcessing", &[Writable("string")]),
        tag(0x001b, "CropHiSpeed", &[Count(7), Writable("int16u"), PrintLookup(&CROP_HI_SPEED)]),
        tag(0x001c, "ExposureTuning", &[
            Count(3),
            Writable("undef"),
            ValueConv(program_shift_value),
            ValueConvInv(|v, _| exposure_steps(v, 6, "")),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x001d, "SerialNumber", &[Protected(1), Writable("string"), NoPrintConv]),
        tag(0x001e, "ColorSpace", &[Writable("int16u"), PrintMap(&[(1, "sRGB"), (2, "Adobe RGB"), (4, "BT.2100")])]),
        tag(0x001f, "VRInfo", &[SubTable(&VR_INFO)]),
        tag(0x0020, "ImageAuthentication", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x0021, "FaceDetect", &[SubTable(&FACE_DETECT)]),
        tag(0x0022, "ActiveD-Lighting", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Low"),
                (3, "Normal"),
                (5, "High"),
                (7, "Extra High"),
                (8, "Extra High 1"),
                (9, "Extra High 2"),
                (10, "Extra High 3"),
                (11, "Extra High 4"),
                (65535, "Auto"),
            ]),
        ]),
        choice(id(0x0023), &[
            info("PictureControlData", &[
                StartsWith(b"01"),
                Binary,
                NotPermanent,
                Protected(1),
                Writable("undef"),
                SubTable(&PICTURE_CONTROL),
            ]),
            info("PictureControlData", &[
                StartsWith(b"02"),
                Binary,
                NotPermanent,
                Protected(1),
                Writable("undef"),
                SubTable(&PICTURE_CONTROL2),
            ]),
            info("PictureControlData", &[
                StartsWith(b"03"),
                Binary,
                NotPermanent,
                Protected(1),
                Writable("undef"),
                SubTable(&PICTURE_CONTROL3),
            ]),
            info("PictureControlData", &[
                Binary,
                NotPermanent,
                Protected(1),
                Writable("undef"),
                SubTable(&PICTURE_CONTROL_UNKNOWN),
            ]),
        ]),
        tag(0x0024, "WorldTime", &[SubTable(&WORLD_TIME)]),
        tag(0x0025, "ISOInfo", &[SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&ISO_INFO) })]),
        tag(0x002a, "VignetteControl", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (3, "Normal"), (5, "High")]),
        ]),
        tag(0x002b, "DistortInfo", &[SubTable(&DISTORT_INFO)]),
        tag(0x002c, "UnknownInfo", &[SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&UNKNOWN_INFO) })]),
        tag(0x0032, "UnknownInfo2", &[SubDirectory(&SubDir {
            byte_order: "BigEndian",
            ..SubDir::of(&UNKNOWN_INFO2)
        })]),
        tag(0x0034, "ShutterMode", &[
            Writable("int16u"),
            DataMember("ShutterMode"),
            RawConv(|v, cx| cx.keep("ShutterMode", v)),
            PrintMap(&[
                (0, "Mechanical"),
                (16, "Electronic"),
                (48, "Electronic Front Curtain"),
                (64, "Electronic (Movie)"),
                (80, "Auto (Mechanical)"),
                (81, "Auto (Electronic Front Curtain)"),
                (96, "Electronic (High Speed)"),
            ]),
        ]),
        choice(id(0x0035), &[
            info("HDRInfo", &[DataCondition(|cx| cx.count != 6), SubTable(&HDR_INFO)]),
            info("HDRInfo2", &[SubTable(&HDR_INFO2)]),
        ]),
        tag(0x0037, "MechanicalShutterCount", &[Writable("int32u")]),
        tag(0x0039, "LocationInfo", &[SubTable(&LOCATION_INFO)]),
        tag(0x003d, "BlackLevel", &[Count(4), Writable("int16u")]),
        tag(0x003e, "ImageSizeRAW", &[PrintMap(&[(1, "Large"), (2, "Medium"), (3, "Small")])]),
        tag(0x003f, "WhiteBalanceFineTune", &[Count(2), Writable("rational64s")]),
        tag(0x0044, "JPGCompression", &[
            RawConv(|v, _| when(v.truthy(), v)),
            PrintMap(&[(1, "Size Priority"), (3, "Optimal Quality")]),
        ]),
        tag(0x0045, "CropArea", &[Count(4), Writable("int16u")]),
        tag(0x004e, "NikonSettings", &[
            Binary,
            NotPermanent,
            Protected(1),
            Writable("undef"),
            SubTable(&nikon_settings::MAIN),
        ]),
        tag(0x004f, "ColorTemperatureAuto", &[Writable("int16u")]),
        tag(0x0051, "MakerNotes0x51", &[
            Binary,
            NotPermanent,
            Protected(1),
            Writable("undef"),
            SubTable(&MAKER_NOTES_0X51),
        ]),
        tag(0x0056, "MakerNotes0x56", &[
            Binary,
            NotPermanent,
            Protected(1),
            Writable("undef"),
            SubTable(&MAKER_NOTES_0X56),
        ]),
        tag(0x0080, "ImageAdjustment", &[Writable("string")]),
        tag(0x0081, "ToneComp", &[Writable("string")]),
        tag(0x0082, "AuxiliaryLens", &[Writable("string")]),
        tag(0x0083, "LensType", &[
            Writable("int8u"),
            PrintConv(|v, _| {
                let names = [(0, "MF"), (1, "D"), (2, "G"), (3, "VR"), (4, "1"), (5, "FT-1"), (6, "E"), (7, "AF-P")];
                let lens = lens_type(v, &names);
                match re!("FT-1 ").changed(&lens, "") {
                    Some(lens) => cat![lens, " FT-1"],
                    None => lens,
                }
            }),
            PrintConvInv(|v, _| {
                let mut bits = Value::from(0);
                if re!(r"(?i)\bMF\b").is_match(v) {
                    bits = &bits | 0x01;
                }
                if re!(r"(?i)\bD\b").is_match(v) {
                    bits = &bits | 0x02;
                }
                if re!(r"(?i)\bG\b").is_match(v) {
                    bits = &bits | 0x06;
                }
                if re!(r"(?i)\bVR\b").is_match(v) {
                    bits = &bits | 0x08;
                }
                if re!(r"\b1\b").is_match(v) {
                    bits = &bits | 0x10;
                }
                if re!(r"(?i)\bFT-1").is_match(v) {
                    bits = &bits | 0x20;
                }
                if re!(r"(?i)\bAF-P").is_match(v) {
                    bits = &bits | 0x80;
                }
                if re!(r"(?i)\bE\b").is_match(v) {
                    bits = &bits | 0x46;
                }
                bits
            }),
        ]),
        tag(0x0084, "Lens", &[
            Count(4),
            Writable("rational64u"),
            PrintConv(|v, _| print_lens_info(v)),
            PrintConvInv(|v, _| convert_lens_info(v)),
        ]),
        tag(0x0085, "ManualFocusDistance", &[Writable("rational64u")]),
        tag(0x0086, "DigitalZoom", &[Writable("rational64u")]),
        tag(0x0087, "FlashMode", &[
            Writable("int8u"),
            PrintMap(&[
                (0, "Did Not Fire"),
                (1, "Fired, Manual"),
                (3, "Not Ready"),
                (7, "Fired, External"),
                (8, "Fired, Commander Mode"),
                (9, "Fired, TTL Mode"),
                (18, "LED Light"),
            ]),
        ]),
        choice(id(0x0088), &[
            info("AFInfo", &[
                Condition(|cx| re!("(?i)^NIKON D").is_match(cx.model())),
                SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&AF_INFO) }),
            ]),
            info("AFInfo", &[SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&AF_INFO) })]),
        ]),
        tag(0x0089, "ShootingMode", &[Writable("int16u"), PrintConv(shooting_mode)]),
        tag(0x008b, "LensFStops", &[
            Count(4),
            Writable("undef"),
            ValueConv(|v, _| {
                let [a, b, c] = unpack("C3", v).array();
                if c.truthy() { a * (b / c) } else { 0.into() }
            }),
            ValueConvInv(|v, _| {
                let a = int(v * 12 + 0.5);
                if a < 256 { pack!("C4", a, 1, 12, 0) } else { Undef }
            }),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x008c, "ContrastCurve", &[Binary, Protected(1), Writable("undef"), Drop(1)]),
        tag(0x008d, "ColorHue", &[Writable("string")]),
        tag(0x008f, "SceneMode", &[Writable("string")]),
        tag(0x0090, "LightSource", &[Writable("string")]),
        choice(id(0x0091), &[
            info("ShotInfoD40", &[
                StartsWith(b"0209"),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D40)
                }),
            ]),
            info("ShotInfoD80", &[
                StartsWith(b"0208"),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D80)
                }),
            ]),
            info("ShotInfoD90", &[
                StartsWith(b"0213"),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D90)
                }),
            ]),
            info("ShotInfoD3a", &[
                DataCondition(|cx| cx.data.starts_with("0210") && cx.count == 5399),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D3A)
                }),
            ]),
            info("ShotInfoD3b", &[
                DataCondition(|cx| cx.data.starts_with("0210") && (cx.count == 5408 || cx.count == 5412)),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D3B)
                }),
            ]),
            info("ShotInfoD3X", &[
                DataCondition(|cx| cx.data.starts_with("0214") && cx.count == 5409),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D3X)
                }),
            ]),
            info("ShotInfoD3S", &[
                DataCondition(|cx| cx.data.starts_with("0218") && (cx.count == 5356 || cx.count == 5388)),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D3S)
                }),
            ]),
            info("ShotInfoD300a", &[
                DataCondition(|cx| cx.data.starts_with("0210") && cx.count == 5291),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D300A)
                }),
            ]),
            info("ShotInfoD300b", &[
                DataCondition(|cx| cx.data.starts_with("0210") && cx.count == 5303),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D300B)
                }),
            ]),
            info("ShotInfoD300S", &[
                DataCondition(|cx| cx.data.starts_with("0216") && cx.count == 5311),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D300S)
                }),
            ]),
            info("ShotInfoD700", &[
                DataCondition(|cx| cx.data.starts_with("0212") && cx.count == 5312),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D700)
                }),
            ]),
            info("ShotInfoD780", &[
                StartsWith(b"0245"),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D780)
                }),
            ]),
            info("ShotInfoD7500", &[
                StartsWith(b"0242"),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D7500)
                }),
            ]),
            info("ShotInfoD800", &[
                StartsWith(b"0222"),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D800)
                }),
            ]),
            info("ShotInfoD810", &[
                StartsWith(b"0233"),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D810)
                }),
            ]),
            info("ShotInfoD850", &[
                StartsWith(b"0243"),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D850)
                }),
            ]),
            info("ShotInfoD5000", &[
                DataCondition(|cx| cx.data.starts_with("0215") && cx.count == 6745),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D5000)
                }),
            ]),
            info("ShotInfoD5100", &[
                DataCondition(|cx| cx.data.starts_with("0221") && cx.count == 8902),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D5100)
                }),
            ]),
            info("ShotInfoD5200", &[
                DataCondition(|cx| cx.data.starts_with("0226") && cx.count == 11587),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D5200)
                }),
            ]),
            info("ShotInfoD7000", &[
                StartsWith(b"0220"),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D7000)
                }),
            ]),
            info("ShotInfoD4", &[
                StartsWith(b"0223"),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D4)
                }),
            ]),
            info("ShotInfoD4S", &[
                StartsWith(b"0231"),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D4S)
                }),
            ]),
            info("ShotInfoD500", &[
                DataCondition(|cx| re!("^023[89]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D500)
                }),
            ]),
            info("ShotInfoD6", &[
                StartsWith(b"0246"),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D6)
                }),
            ]),
            info("ShotInfoD610", &[
                StartsWith(b"0232"),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_D610)
                }),
            ]),
            info("ShotInfoZ6III", &[
                DataCondition(|cx| re!("^08(09|10|11)").is_match(cx.data)),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_Z6III)
                }),
            ]),
            info("ShotInfoZ7II", &[
                DataCondition(|cx| re!("^080[0123478]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_Z7II)
                }),
            ]),
            info("ShotInfoZ8", &[
                StartsWith(b"0806"),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_Z8)
                }),
            ]),
            info("ShotInfoZ9", &[
                StartsWith(b"0805"),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO_Z9)
                }),
            ]),
            info("ShotInfo02xx", &[
                DataCondition(|cx| re!("^0[28]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    byte_order: "BigEndian",
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&SHOT_INFO)
                }),
                Drop(50000),
            ]),
            info("ShotInfoUnknown", &[
                NotWritable,
                SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&SHOT_INFO) }),
            ]),
        ]),
        tag(0x0092, "HueAdjustment", &[Writable("int16s")]),
        tag(0x0093, "NEFCompression", &[Writable("int16u"), PrintMap(NEF_COMPRESSION)]),
        tag(0x0094, "SaturationAdj", &[Writable("int16s")]),
        tag(0x0095, "NoiseReduction", &[Writable("string")]),
        tag(0x0096, "NEFLinearizationTable", &[Binary, Protected(1), Writable("undef")]),
        choice(id(0x0097), &[
            info("ColorBalance0100", &[
                StartsWith(b"0100"),
                SubDirectory(&SubDir { start: Some(Start::Value(72)), ..SubDir::of(&COLOR_BALANCE1) }),
            ]),
            info("ColorBalance0102", &[
                StartsWith(b"0102"),
                SubDirectory(&SubDir { start: Some(Start::Value(10)), ..SubDir::of(&COLOR_BALANCE2) }),
            ]),
            info("ColorBalance0103", &[
                StartsWith(b"0103"),
                SubDirectory(&SubDir { start: Some(Start::Value(20)), ..SubDir::of(&COLOR_BALANCE3) }),
            ]),
            info("ColorBalance0205", &[
                StartsWith(b"0205"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    dir_offset: Some(14),
                    ..SubDir::of(&COLOR_BALANCE2)
                }),
            ]),
            info("ColorBalance0209", &[
                DataCondition(|cx| re!("^02(09|12|14)").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(284),
                    dir_offset: Some(10),
                    ..SubDir::of(&COLOR_BALANCE4)
                }),
            ]),
            info("ColorBalance02", &[
                DataCondition(|cx| re!(r"^02(\d{2})").captures(cx.data).is_some_and(|c| c[1] < 11)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(284),
                    dir_offset: Some(6),
                    ..SubDir::of(&COLOR_BALANCE2)
                }),
            ]),
            info("ColorBalance0211", &[
                StartsWith(b"0211"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(284),
                    dir_offset: Some(16),
                    ..SubDir::of(&COLOR_BALANCE4)
                }),
            ]),
            info("ColorBalance0213", &[
                StartsWith(b"0213"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(284),
                    dir_offset: Some(10),
                    ..SubDir::of(&COLOR_BALANCE2)
                }),
            ]),
            info("ColorBalance0215", &[
                DataCondition(|cx| re!("^021[567]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(284),
                    dir_offset: Some(4),
                    ..SubDir::of(&COLOR_BALANCE4)
                }),
            ]),
            info("ColorBalance0219", &[
                DataCondition(|cx| re!("^02(19|2[1234])").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    dir_offset: Some(124),
                    ..SubDir::of(&COLOR_BALANCE2)
                }),
            ]),
            info("ColorBalanceUnknown1", &[
                DataCondition(|cx| re!("^0(220|6)").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(284),
                    ..SubDir::of(&COLOR_BALANCE_UNKNOWN)
                }),
            ]),
            info("ColorBalanceUnknown2", &[
                DataCondition(|cx| re!("^0(18|[248])").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&COLOR_BALANCE_UNKNOWN2)
                }),
            ]),
            info("ColorBalanceUnknown", &[SubTable(&COLOR_BALANCE_UNKNOWN)]),
        ]),
        choice(id(0x0098), &[
            info("LensData0100", &[StartsWith(b"0100"), SubTable(&LENS_DATA00)]),
            info("LensData0101", &[StartsWith(b"0101"), SubTable(&LENS_DATA01)]),
            info("LensData0201", &[
                DataCondition(|cx| re!("^020[1-3]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA01)
                }),
            ]),
            info("LensData0204", &[
                StartsWith(b"0204"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0204)
                }),
            ]),
            info("LensData0400", &[
                DataCondition(|cx| re!("^040[01]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0400)
                }),
            ]),
            info("LensData0402", &[
                StartsWith(b"0402"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0402)
                }),
            ]),
            info("LensData0403", &[
                StartsWith(b"0403"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0403)
                }),
            ]),
            info("LensData0800", &[
                DataCondition(|cx| re!("^080[012]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0800)
                }),
            ]),
            info("LensDataUnknown", &[SubDirectory(&SubDir {
                process: Some(process_nikon_encrypted),
                write: Some(write_nikon_encrypted),
                decrypt_start: Some(4),
                ..SubDir::of(&LENS_DATA_UNKNOWN)
            })]),
        ]),
        tag(0x0099, "RawImageCenter", &[Count(2), Writable("int16u")]),
        tag(0x009a, "SensorPixelSize", &[
            Count(2),
            Writable("rational64u"),
            PrintConv(|v, _| {
                let v = re!(" ").replace(v, " x ");
                cat![v, " um"]
            }),
            PrintConvInv(|v, _| v.tr("a-zA-Z", " ", "")),
        ]),
        tag(0x009c, "SceneAssist", &[Writable("string")]),
        tag(0x009d, "DateStampMode", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Date & Time"), (2, "Date"), (3, "Date Counter")]),
        ]),
        tag(0x009e, "RetouchHistory", &[
            Count(10),
            Writable("int16u"),
            ValueConv(|v, _| re!("( 0)+$").replace(v, "")),
            ValueConvInv(|v, _| {
                // (this should make 10 numbers, but the numbers aren't counted correctly in ExifTool)
                cat![v, repeat(" 0", if re!(r" \d+").is_match(v) { 8 } else { 9 })]
            }),
            PrintConvs(&[
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
                Conv::Map(RETOUCH_VALUES),
            ]),
        ]),
        tag(0x00a0, "SerialNumber", &[Writable("string")]),
        tag(0x00a2, "ImageDataSize", &[Writable("int32u")]),
        tag(0x00a5, "ImageCount", &[Writable("int32u")]),
        tag(0x00a6, "DeletedImageCount", &[Writable("int32u")]),
        tag(0x00a7, "ShutterCount", &[
            Protected(1),
            Writable("int32u"),
            PrintConv(|v, _| if v == 4294965247 { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| if v == "n/a" { Value::Int(4294965247) } else { v.clone() }),
        ]),
        choice(id(0x00a8), &[
            info("FlashInfo0100", &[
                DataCondition(|cx| re!("^010[01]").is_match(cx.data)),
                SubTable(&FLASH_INFO0100),
            ]),
            info("FlashInfo0102", &[StartsWith(b"0102"), SubTable(&FLASH_INFO0102)]),
            info("FlashInfo0103", &[
                DataCondition(|cx| re!("^010[345]").is_match(cx.data)),
                SubTable(&FLASH_INFO0103),
            ]),
            info("FlashInfo0106", &[StartsWith(b"0106"), SubTable(&FLASH_INFO0106)]),
            info("FlashInfo0107", &[
                DataCondition(|cx| re!("^010[78]").is_match(cx.data)),
                SubTable(&FLASH_INFO0107),
            ]),
            info("FlashInfo0300", &[
                DataCondition(|cx| re!("^030[01]").is_match(cx.data)),
                SubTable(&FLASH_INFO0300),
            ]),
            info("FlashInfoUnknown", &[SubTable(&FLASH_INFO_UNKNOWN)]),
        ]),
        tag(0x00a9, "ImageOptimization", &[Writable("string")]),
        tag(0x00aa, "Saturation", &[Writable("string")]),
        tag(0x00ab, "VariProgram", &[Writable("string")]),
        tag(0x00ac, "ImageStabilization", &[Writable("string")]),
        tag(0x00ad, "AFResponse", &[Writable("string")]),
        choice(id(0x00b0), &[
            info("MultiExposure", &[StartsWith(b"0100"), SubTable(&MULTI_EXPOSURE)]),
            info("MultiExposure", &[
                StartsWith(b"0101"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&MULTI_EXPOSURE) }),
            ]),
            info("MultiExposure2", &[
                DataCondition(|cx| re!("^010[23]").is_match(cx.data)),
                SubTable(&MULTI_EXPOSURE2),
            ]),
        ]),
        tag(0x00b1, "HighISONoiseReduction", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Minimal"),
                (2, "Low"),
                (3, "Medium Low"),
                (4, "Normal"),
                (5, "Medium High"),
                (6, "High"),
            ]),
        ]),
        tag(0x00b3, "ToningEffect", &[Writable("string")]),
        tag(0x00b6, "PowerUpTime", &[
            Group2("Time"),
            Writable("undef"),
            Shift("Time"),
            RawConv(|v, _| {
                if v.len() < 7 {
                    return v.clone();
                }
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", get16u(v, 0), unpack("x2C5", v))
            }),
            RawConvInv(|v, _| {
                let format = if byte_order() == "II" { "vC6" } else { "nC6" };
                pack!(format, re!(r"\d+").find_all(v), 0)
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        choice(id(0x00b7), &[
            info("AFInfo2", &[StartsWith(b"0100"), SubTable(&AF_INFO2_V0100)]),
            info("AFInfo2", &[StartsWith(b"0101"), SubTable(&AF_INFO2_V0101)]),
            info("AFInfo2", &[DataCondition(|cx| re!("^020[01]").is_match(cx.data)), SubTable(&AF_INFO2_V0200)]),
            info("AFInfo2", &[DataCondition(|cx| re!("^030[01]").is_match(cx.data)), SubTable(&AF_INFO2_V0300)]),
            info("AFInfo2", &[DataCondition(|cx| re!("^040[012]").is_match(cx.data)), SubTable(&AF_INFO2_V0400)]),
        ]),
        choice(id(0x00b8), &[
            info("FileInfo", &[
                DataCondition(is_little_endian),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&FILE_INFO) }),
            ]),
            info("FileInfo", &[SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&FILE_INFO) })]),
        ]),
        tag(0x00b9, "AFTune", &[SubTable(&AF_TUNE)]),
        tag(0x00bb, "RetouchInfo", &[SubTable(&RETOUCH_INFO)]),
        tag(0x00bd, "PictureControlData", &[
            Binary,
            NotPermanent,
            Protected(1),
            Writable("undef"),
            SubTable(&PICTURE_CONTROL),
        ]),
        tag(0x00bf, "SilentPhotography", &[PrintMap(OFF_ON)]),
        tag(0x00c3, "BarometerInfo", &[SubTable(&BAROMETER_INFO)]),
        tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), NotWritable, SubTable(&print_im::MAIN)]),
        tag(0x0e01, "NikonCaptureData", &[
            Binary,
            NotPermanent,
            Protected(1),
            Writable("undef"),
            SubDirectory(&SubDir { dir_name: "NikonCapture", ..SubDir::of(&nikon_capture::MAIN) }),
            Drop(1),
        ]),
        tag(0x0e09, "NikonCaptureVersion", &[NotPermanent, Writable("string"), NoPrintConv]),
        tag(0x0e0e, "NikonCaptureOffsets", &[
            NotPermanent,
            Writable("undef"),
            SubDirectory(&SubDir {
                start: Some(Start::Value(4)),
                validate: Some(|f| f.value.starts_with("0100")),
                ..SubDir::of(&CAPTURE_OFFSETS)
            }),
        ]),
        tag(0x0e10, "NikonScanIFD", &[
            Group1("NikonScan"),
            Group2("Image"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&SCAN) }),
            SubIfd(1),
        ]),
        choice(id(0x0e13), &[
            info("NikonCaptureEditVersions", &[
                Condition(|cx| cx.option("ExtractEmbedded").truthy()),
                NotPermanent,
                Writable("undef"),
                SubDirectory(&SubDir {
                    dir_name: "NikonCaptureEditVersions",
                    process: Some(process_edit_versions),
                    write: Some(no_versions),
                    ..SubDir::of(&nikon_capture::MAIN)
                }),
                Drop(1),
            ]),
            info("NikonCaptureEditVersions", &[Binary, NotPermanent, Protected(1), Writable("undef"), Drop(1)]),
        ]),
        tag(0x0e1d, "NikonICCProfile", &[
            Binary,
            Protected(1),
            Writable("undef"),
            SubDirectory(&SubDir { dir_name: "NikonICCProfile", ..SubDir::of(&icc_profile::MAIN) }),
            WriteCheck(|v, _| validate_icc(&v.to_str()).into()),
        ]),
        tag(0x0e1e, "NikonCaptureOutput", &[
            Binary,
            NotPermanent,
            Protected(1),
            Writable("undef"),
            SubDirectory(&SubDir { validate: Some(|f| f.value.starts_with("0100")), ..SubDir::of(&CAPTURE_OUTPUT) }),
        ]),
        tag(0x0e22, "NEFBitDepth", &[
            Protected(1),
            Count(4),
            Writable("int16u"),
            PrintText(&[
                ("0 0 0 0", "n/a (JPEG)"),
                ("12 0 0 0", "12"),
                ("14 0 0 0", "14"),
                ("16 16 16 0", "16 x 3"),
                ("8 8 8 0", "8 x 3"),
            ]),
        ]),
    ],
    ..TableDef::new("Nikon::Main")
};

/// MakerNotes0x51 - compression info for Z8 and Z9.
pub static MAKER_NOTES_0X51: TableDef = TableDef {
    groups: ["MakerNotes", "", ""],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "FirmwareVersion51", &[
            Format("string[8]"),
            NotWritable,
            ValueConv(|v, _| re!("..").find_all(v).join(".")),
        ]),
        tag(10, "NEFCompression", &[Format("int16u"), PrintMap(NEF_COMPRESSION)]),
    ],
    ..TableDef::binary_rw("Nikon::MakerNotes0x51")
};

/// MakerNotes0x56 - burst info for Z8 and Z9.
pub static MAKER_NOTES_0X56: TableDef = TableDef {
    groups: ["MakerNotes", "", ""],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(4), id(12)],
    tags: &[
        tag(0, "FirmwareVersion56", &[
            Format("string[4]"),
            NotWritable,
            ValueConv(|v, _| re!(r"(\d{2})").replace(v, "$1.")),
        ]),
        tag(4, "BurstFlag", &[
            Hidden,
            Format("int32u"),
            RawConv(|v, cx| {
                cx.set("BurstFlag", v);
                Undef
            }),
        ]),
        tag(8, "BurstShotNumber", &[Condition(|cx| cx.get("BurstFlag").truthy()), Format("int32u")]),
        tag(12, "PixelShiftActive", &[
            RawConv(|v, cx| cx.keep("PixelShiftActive", v)),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        key("4.1", "BurstStartSlotNumber", &[
            Condition(|cx| cx.get("BurstFlag").truthy()),
            Format("int32u"),
            Mask(0x20000000),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        key("4.2", "BurstStartFolderNumber", &[
            Condition(|cx| cx.get("BurstFlag").truthy()),
            Format("int32u"),
            Mask(0x1ff80000),
        ]),
        key("4.3", "BurstStartImageNumber", &[
            Condition(|cx| cx.get("BurstFlag").truthy()),
            Format("int32u"),
            Mask(0x7ffe0),
        ]),
        key("4.4", "BurstStartImageType", &[
            Condition(|cx| cx.get("BurstFlag").truthy()),
            Format("int32u"),
            Mask(0x1f),
            PrintMap(&[(0, "JPG"), (2, "NEF"), (3, "TIF"), (4, "NDF"), (5, "MOV"), (6, "NEV"), (7, "MP4")]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::MakerNotes0x56")
};

pub static MENU_INFO_Z7II: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(16)],
    tags: &[tag(16, "MenuSettingsOffsetZ7II", &[
        Format("int32u"),
        SubDirectory(&SubDir { start: Some(Start::Directory), ..SubDir::of(&MENU_SETTINGS_Z7II) }),
    ])],
    ..TableDef::binary_rw("Nikon::MenuInfoZ7II")
};

pub static MENU_INFO_Z8: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(16)],
    tags: &[choice(id(16), &[
        info("MenuSettingsOffsetZ8v1", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_lt(cx.get("FirmwareVersion"), "02.00")),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Directory), ..SubDir::of(&MENU_SETTINGS_Z8V1) }),
        ]),
        info("MenuSettingsOffsetZ8v2", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "02.00")),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Directory), ..SubDir::of(&MENU_SETTINGS_Z8V2) }),
        ]),
    ])],
    ..TableDef::binary_rw("Nikon::MenuInfoZ8")
};

pub static MENU_INFO_Z9: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(16)],
    tags: &[choice(id(16), &[
        info("MenuSettingsOffsetZ9", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_lt(cx.get("FirmwareVersion"), "03.00")),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Directory), ..SubDir::of(&MENU_SETTINGS_Z9) }),
        ]),
        info("MenuSettingsOffsetZ9v3", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_lt(cx.get("FirmwareVersion"), "04.00")),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Directory), ..SubDir::of(&MENU_SETTINGS_Z9V3) }),
        ]),
        info("MenuSettingsOffsetZ9v4", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Directory), ..SubDir::of(&MENU_SETTINGS_Z9V4) }),
        ]),
    ])],
    ..TableDef::binary_rw("Nikon::MenuInfoZ9")
};

pub static MENU_SETTINGS_D850: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(1757, "PhotoShootingMenuBankImageArea", &[
        Mask(0x7),
        PrintMap(&[
            (0, "FX (36x24)"),
            (1, "DX (24x16)"),
            (2, "5:4 (30x24)"),
            (3, "1.2x (30x20)"),
            (4, "1:1 (24x24)"),
        ]),
    ])],
    ..TableDef::binary_rw("Nikon::MenuSettingsD850")
};

pub static HIGH_FRAME_RATE_Z9: Names = &[
    (0, "Off"),
    (1, "CH"),
    (2, "CH*"),
    (3, "C30"),
    (4, "C120"),
    (5, "C60"),
    (6, "C15"),
];

pub static MULTIPLE_EXPOSURE_MODE_Z9: Names = &[(0, "Off"), (1, "On"), (2, "On (Series)")];

pub static ISO_AUTO_HI_LIMIT_Z6III: Names = &[
    (5, "ISO 200"),
    (6, "ISO 250"),
    (7, "ISO 320"),
    (8, "ISO 400"),
    (9, "ISO 500"),
    (10, "ISO 640"),
    (11, "ISO 800"),
    (12, "ISO 1000"),
    (13, "ISO 1250"),
    (14, "ISO 1600"),
    (15, "ISO 2000"),
    (16, "ISO 2500"),
    (17, "ISO 3200"),
    (18, "ISO 4000"),
    (19, "ISO 5000"),
    (20, "ISO 6400"),
    (21, "ISO 8000"),
    (22, "ISO 10000"),
    (23, "ISO 12800"),
    (24, "ISO 16000"),
    (25, "ISO 20000"),
    (26, "ISO 25600"),
    (27, "ISO 32000"),
    (28, "ISO 40000"),
    (29, "ISO 51200"),
    (30, "ISO 64000"),
    (31, "ISO Hi 0.3"),
    (32, "ISO Hi 0.7"),
    (33, "ISO Hi 1.0"),
    (35, "ISO Hi 1.7"),
];

pub static METERING_MODE_Z7: Names = &[(0, "Matrix"), (1, "Center"), (2, "Spot"), (3, "Highlight")];

pub static FLASH_CONTROL_MODE_Z7: Names = &[
    (0, "TTL"),
    (1, "Auto External Flash"),
    (2, "GN (distance priority)"),
    (3, "Manual"),
    (4, "Repeating Flash"),
];

pub static FLASH_WIRELESS_OPTION_Z7: Names = &[
    (0, "Off"),
    (1, "Optical AWL"),
    (2, "Optical/Radio AWL"),
    (3, "Radio AWL"),
];

pub static FLASH_REMOTE_CONTROL_Z7: Names = &[(0, "Group"), (1, "Quick Wireless"), (2, "Remote Repeating")];

pub static AF_AREA_MODE_Z9: Names = &[
    (0, "Pinpoint"),
    (1, "Single"),
    (2, "Dynamic"),
    (3, "Wide (S)"),
    (4, "Wide (L)"),
    (5, "3D"),
    (6, "Auto"),
    (11, "Subject Tracking"),
    (12, "Wide (C1)"),
    (13, "Wide (C2)"),
];

pub static VR_MODE_Z9: Names = &[(0, "Off"), (1, "Normal"), (2, "Sport")];

pub static BRACKET_SET_Z9: Names = &[
    (0, "AE/Flash"),
    (1, "AE"),
    (2, "Flash"),
    (3, "White Balance"),
    (4, "Active-D Lighting"),
];

pub static BRACKET_PROGRAM_Z9: Names = &[
    (0, "Disabled"),
    (2, "2F"),
    (3, "3F"),
    (4, "4F"),
    (5, "5F"),
    (7, "7F"),
    (9, "9F"),
];

pub static BRACKET_INCREMENT_Z9: Names = &[
    (0, "0.3"),
    (1, "0.5"),
    (2, "0.7"),
    (3, "1.0"),
    (4, "2.0"),
    (5, "3.0"),
    (6, "1.3"),
    (7, "1.5"),
    (8, "1.7"),
    (9, "2.3"),
    (10, "2.5"),
    (11, "2.7"),
];

pub static SECONDARY_SLOT_FUNCTION_Z9: Names = &[
    (0, "Overflow"),
    (1, "Backup"),
    (2, "NEF Primary + JPG Secondary"),
    (3, "JPG Primary + JPG Secondary"),
];

pub static HDR_LEVEL_Z8: Names = &[(0, "Auto"), (1, "Extra High"), (2, "High"), (3, "Normal"), (4, "Low")];

pub static DYNAMIC_AF_AREA_MODES_Z9: Names = &[(0, "Small"), (1, "Medium"), (2, "Large")];

pub static PORTRAIT_IMPRESSION_BALANCE_Z8: Names = &[(0, "Off"), (1, "Mode 1"), (2, "Mode 2"), (3, "Mode 3")];

pub static PIXEL_SHIFT_NUMBER_SHOTS: Names = &[(0, "4"), (1, "8"), (2, "16"), (3, "32")];

pub static SUBJECT_DETECTION_AREA_MODE_Z6III: Names = &[(0, "Off"), (1, "All"), (2, "Wide (L)"), (3, "Wide (S)")];

pub static MOVIE_SLOW_MOTION: Names = &[(0, "Off"), (1, "On (4x)"), (2, "On (5x)")];

pub static MOVIE_TYPE_Z9: Names = &[
    (1, "H.264 8-bit (MP4)"),
    (2, "H.265 8-bit (MOV)"),
    (3, "H.265 10-bit (MOV)"),
    (4, "ProRes 422 HQ 10-bit (MOV)"),
    (5, "ProRes RAW HQ 12-bit (MOV)"),
    (6, "NRAW 12-bit (NEV)"),
];

pub static MOVIE_FRAME_SIZE_Z9: Names = &[(1, "1920x1080"), (2, "3840x2160"), (3, "7680x4320"), (7, "5376x3024")];

pub static MOVIE_FRAME_RATE_Z6III: Names = &[
    (0, "240p"),
    (1, "200p"),
    (2, "120p"),
    (3, "100p"),
    (4, "60p"),
    (5, "50p"),
    (6, "30p"),
    (7, "25p"),
    (8, "24p"),
];

pub static LANGUAGE_Z9: Names = &[(4, "English"), (5, "Spanish"), (7, "French"), (15, "Portuguese")];

pub static TIME_ZONE_Z9: Names = &[
    (3, "+10:00 (Sydney)"),
    (5, "+09:00 (Tokyo)"),
    (6, "+08:00 (Beijing, Honk Kong, Sinapore)"),
    (10, "+05:45 (Kathmandu)"),
    (11, "+05:30 (New Dehli)"),
    (12, "+05:00 (Islamabad)"),
    (13, "+04:30 (Kabul)"),
    (14, "+04:00 (Abu Dhabi)"),
    (15, "+03:30 (Tehran)"),
    (16, "+03:00 (Moscow, Nairobi)"),
    (17, "+02:00 (Athens, Helsinki)"),
    (18, "+01:00 (Madrid, Paris, Berlin)"),
    (19, "+00:00 (London)"),
    (20, "-01:00 (Azores)"),
    (21, "-02:00 (Fernando de Noronha)"),
    (22, "-03:00 (Buenos Aires, Sao Paulo)"),
    (23, "-03:30 (Newfoundland)"),
    (24, "-04:00 (Manaus, Caracas)"),
    (25, "-05:00 (New York, Toronto, Lima)"),
    (26, "-06:00 (Chicago, Mexico City)"),
    (27, "-07:00 (Denver)"),
    (28, "-08:00 (Los Angeles, Vancouver)"),
    (29, "-09:00 (Anchorage)"),
    (30, "-10:00 (Hawaii)"),
];

pub static MONITOR_BRIGHTNESS_Z9: Names = &[
    (0, "-5"),
    (1, "-4"),
    (2, "-3"),
    (3, "-2"),
    (4, "-1"),
    (5, "0"),
    (6, "1"),
    (7, "2"),
    (8, "3"),
    (9, "4"),
    (10, "5"),
    (14, "Hi1"),
    (15, "Hi2"),
    (16, "Lo2"),
    (17, "Lo1"),
];

pub static MENU_SETTINGS_Z6III: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[
        id(360),
        id(444),
        id(492),
        id(496),
        id(536),
        id(724),
        id(748),
        id(832),
        id(838),
        id(852),
        id(880),
        id(904),
        id(1050),
    ],
    is_sub_dir: &[id(1255)],
    tags: &[
        tag(360, "SingleFrame", &[RawConv(|v, cx| cx.keep("SingleFrame", v))]),
        tag(364, "HighFrameRate", &[PrintMap(HIGH_FRAME_RATE_Z9)]),
        tag(444, "MultipleExposureMode", &[
            RawConv(|v, cx| cx.keep("MultipleExposureMode", v)),
            PrintMap(MULTIPLE_EXPOSURE_MODE_Z9),
        ]),
        tag(446, "MultiExposureShots", &[Condition(|cx| cx.get("MultipleExposureMode") != 0)]),
        tag(476, "IntervalDurationHours", &[Format("int32u")]),
        tag(480, "IntervalDurationMinutes", &[Format("int32u")]),
        tag(484, "IntervalDurationSeconds", &[Format("int32u")]),
        tag(492, "Intervals", &[Format("int32u"), RawConv(|v, cx| cx.keep("IntervalShootingIntervals", v))]),
        tag(496, "ShotsPerInterval", &[
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingShotsPerInterval", v)),
        ]),
        tag(500, "IntervalExposureSmoothing", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(502, "IntervalPriority", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(536, "FocusShiftNumberShots", &[RawConv(|v, cx| cx.keep("FocusShiftNumberShots", v))]),
        tag(540, "FocusShiftStepWidth", &[]),
        tag(544, "FocusShiftInterval", &[PrintConv(|v, _| {
            if v == 1 { "1 Second".into() } else { sprintf!("%.0f Seconds", v) }
        })]),
        tag(548, "FocusShiftExposureLock", &[PrintMap(OFF_ON)]),
        tag(648, "AutoISO", &[PrintMap(OFF_ON)]),
        tag(650, "ISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z6III),
        ]),
        tag(718, "DiffractionCompensation", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(719, "AutoDistortionControl", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(720, "FlickerReductionShooting", &[PrintMap(OFF_ON)]),
        tag(722, "NikonMeteringMode", &[PrintMap(METERING_MODE_Z7)]),
        tag(724, "FlashControlMode", &[
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE_Z7),
        ]),
        tag(730, "FlashGNDistance", &[
            Condition(|cx| cx.get("FlashControlMode") == 2),
            Unknown,
            ValueConv(|v, _| v + 3),
            PrintMap(FLASH_GN_DISTANCE),
        ]),
        tag(734, "FlashOutput", &[
            Condition(|cx| cx.get("FlashControlMode") >= 3),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(742, "FlashWirelessOption", &[Unknown, PrintMap(FLASH_WIRELESS_OPTION_Z7)]),
        tag(744, "FlashRemoteControl", &[Unknown, PrintMap(FLASH_REMOTE_CONTROL_Z7)]),
        tag(748, "FlashMasterControlMode", &[
            RawConv(|v, cx| cx.keep("FlashGroupOptionsMasterMode", v)),
            PrintMap(FLASH_GROUP_OPTIONS_MODE),
        ]),
        tag(750, "FlashMasterCompensation", &[
            Condition(|cx| cx.get("FlashGroupOptionsMasterMode") != 3),
            Unknown,
            Format("int8s"),
            ValueConv(|v, _| v / 6),
            ValueConvInv(|v, _| 6 * v),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(754, "FlashMasterOutput", &[
            Condition(|cx| cx.get("FlashGroupOptionsMasterMode") == 1),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(832, "AFAreaMode", &[RawConv(|v, cx| cx.keep("AFAreaMode", v)), PrintMap(AF_AREA_MODE_Z9)]),
        tag(834, "VRMode", &[PrintMap(VR_MODE_Z9)]),
        tag(838, "BracketSet", &[RawConv(|v, cx| cx.keep("BracketSet", v)), PrintMap(BRACKET_SET_Z9)]),
        tag(840, "BracketProgram", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_PROGRAM_Z9)]),
        tag(842, "BracketIncrement", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_INCREMENT_Z9)]),
        tag(852, "HDR", &[RawConv(|v, cx| cx.keep("HDR", v)), PrintMap(MULTIPLE_EXPOSURE_MODE_Z9)]),
        tag(858, "SecondarySlotFunction", &[PrintMap(SECONDARY_SLOT_FUNCTION_Z9)]),
        tag(864, "HDRLevel", &[Condition(|cx| cx.get("HDR") != "0"), PrintMap(HDR_LEVEL_Z8)]),
        tag(868, "Slot2JpgSize", &[
            Unknown,
            PrintMap(&[(0, "Large (6048x4032)"), (1, "Medium (4528x3024)"), (2, "Small (3024x2016)")]),
        ]),
        tag(878, "SubjectDetection", &[PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(880, "DynamicAFAreaSize", &[
            Condition(|cx| cx.get("AFAreaMode") == 2),
            RawConv(|v, cx| cx.keep("DynamicAFAreaSize", v)),
            PrintMap(DYNAMIC_AF_AREA_MODES_Z9),
        ]),
        tag(884, "ToneMap", &[Unknown, PrintMap(&[(0, "SDR"), (1, "HLG")])]),
        tag(888, "PortraitImpressionBalance", &[PrintMap(PORTRAIT_IMPRESSION_BALANCE_Z8)]),
        tag(902, "HighFrequencyFlickerReduction", &[Unknown, PrintMap(OFF_ON)]),
        tag(904, "PixelShiftShooting", &[
            RawConv(|v, cx| cx.keep("PixelShiftShooting", v)),
            PrintMap(MULTIPLE_EXPOSURE_MODE_Z9),
        ]),
        tag(906, "PixelShiftNumberShots", &[
            Condition(|cx| cx.get("PixelShiftShooting") > 0),
            PrintMap(PIXEL_SHIFT_NUMBER_SHOTS),
        ]),
        tag(908, "PixelShiftDelay", &[
            Condition(|cx| cx.get("PixelShiftShooting") > 0),
            PrintConv(|v, _| if v == 0 { "No Delay".into() } else { sprintf!("%.0f sec", v) }),
        ]),
        tag(910, "PixelShiftInterval", &[
            Condition(|cx| cx.get("PixelShiftShooting") > 0),
            PrintConv(|v, _| if v == 0 { "No Delay".into() } else { sprintf!("%.0f sec", v) }),
        ]),
        tag(1002, "SubjectDetectionAreaMF", &[PrintMap(SUBJECT_DETECTION_AREA_MODE_Z6III)]),
        tag(1004, "LinkVRToFocusPoint", &[Unknown, PrintMap(OFF_ON)]),
        tag(1046, "MovieSlowMotion", &[Unknown, PrintMap(MOVIE_SLOW_MOTION)]),
        tag(1050, "MovieType", &[RawConv(|v, cx| cx.keep("MovieType", v)), PrintMap(MOVIE_TYPE_Z9)]),
        tag(1162, "MovieFrameSize", &[Unknown, PrintMap(MOVIE_FRAME_SIZE_Z9)]),
        tag(1164, "MovieFrameRate", &[
            Condition(|cx| cx.get("MovieType") != 1),
            Unknown,
            PrintMap(MOVIE_FRAME_RATE_Z6III),
        ]),
        tag(1255, "CustomSettingsZ6III", &[Format("undef[700]"), SubTable(&nikon_custom::SETTINGS_Z6III)]),
        tag(2300, "Language", &[Unknown, PrintMap(LANGUAGE_Z9)]),
        tag(2302, "TimeZone", &[PrintMap(TIME_ZONE_Z9)]),
        tag(2308, "MonitorBrightness", &[Unknown, PrintMap(MONITOR_BRIGHTNESS_Z9)]),
        tag(2444, "EmptySlotRelease", &[Unknown, PrintMap(&[(0, "Disable Release"), (1, "Enable Release")])]),
        tag(2450, "EnergySavingMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(2476, "USBPowerDelivery", &[Unknown, PrintMap(OFF_ON)]),
        tag(2480, "SaveFocusPosition", &[Unknown, PrintMap(OFF_ON)]),
        tag(2487, "SilentPhotography", &[Unknown, PrintMap(OFF_ON)]),
        tag(2496, "AirplaneMode", &[Unknown, PrintMap(OFF_ON)]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ6III")
};

pub static IMAGE_AREA_Z9: Names = &[(0, "FX"), (1, "DX"), (4, "16:9"), (8, "1:1")];

pub static MENU_SETTINGS_Z6II_IV2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(360), id(448), id(496), id(500), id(540), id(712), id(736), id(832)],
    is_sub_dir: &[id(1167)],
    tags: &[
        tag(360, "SingleFrame", &[RawConv(|v, cx| cx.keep("SingleFrame", v))]),
        tag(364, "HighFrameRate", &[PrintMap(HIGH_FRAME_RATE_Z9)]),
        tag(448, "MultipleExposureMode", &[
            RawConv(|v, cx| cx.keep("MultipleExposureMode", v)),
            PrintMap(MULTIPLE_EXPOSURE_MODE_Z9),
        ]),
        tag(450, "MultiExposureShots", &[Condition(|cx| cx.get("MultipleExposureMode") != 0)]),
        tag(480, "IntervalDurationHours", &[Format("int32u")]),
        tag(484, "IntervalDurationMinutes", &[Format("int32u")]),
        tag(488, "IntervalDurationSeconds", &[Format("int32u")]),
        tag(496, "Intervals", &[Format("int32u"), RawConv(|v, cx| cx.keep("IntervalShootingIntervals", v))]),
        tag(500, "ShotsPerInterval", &[
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingShotsPerInterval", v)),
        ]),
        tag(504, "IntervalExposureSmoothing", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(506, "IntervalPriority", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(540, "FocusShiftNumberShots", &[RawConv(|v, cx| cx.keep("FocusShiftNumberShots", v))]),
        tag(544, "FocusShiftStepWidth", &[]),
        tag(548, "FocusShiftInterval", &[PrintConv(|v, _| {
            if v == 1 { "1 Second".into() } else { sprintf!("%.0f Seconds", v) }
        })]),
        tag(552, "FocusShiftExposureLock", &[PrintMap(OFF_ON)]),
        tag(618, "PhotoShootingMenuBankImageArea", &[PrintMap(IMAGE_AREA_Z9)]),
        tag(634, "AutoISO", &[PrintMap(OFF_ON)]),
        tag(636, "ISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z6III),
        ]),
        tag(706, "DiffractionCompensation", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(710, "NikonMeteringMode", &[PrintMap(METERING_MODE_Z7)]),
        tag(712, "FlashControlMode", &[
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE_Z7),
        ]),
        tag(718, "FlashGNDistance", &[
            Condition(|cx| cx.get("FlashControlMode") == 2),
            Unknown,
            ValueConv(|v, _| v + 3),
            PrintMap(FLASH_GN_DISTANCE),
        ]),
        tag(722, "FlashOutput", &[
            Condition(|cx| cx.get("FlashControlMode") >= 3),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(730, "FlashWirelessOption", &[Unknown, PrintMap(FLASH_WIRELESS_OPTION_Z7)]),
        tag(732, "FlashRemoteControl", &[Unknown, PrintMap(FLASH_REMOTE_CONTROL_Z7)]),
        tag(736, "FlashMasterControlMode", &[
            RawConv(|v, cx| cx.keep("FlashGroupOptionsMasterMode", v)),
            PrintMap(FLASH_GROUP_OPTIONS_MODE),
        ]),
        tag(738, "FlashMasterCompensation", &[
            Condition(|cx| cx.get("FlashGroupOptionsMasterMode") != 3),
            Unknown,
            Format("int8s"),
            ValueConv(|v, _| v / 6),
            ValueConvInv(|v, _| 6 * v),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(742, "FlashMasterOutput", &[
            Condition(|cx| cx.get("FlashGroupOptionsMasterMode") == 1),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(822, "VRMode", &[PrintMap(VR_MODE_Z9)]),
        tag(832, "AFAreaMode", &[RawConv(|v, cx| cx.keep("AFAreaMode", v)), PrintMap(AF_AREA_MODE_Z9)]),
        tag(866, "SubjectDetection", &[PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(912, "LinkVRToFocusPoint", &[Unknown, PrintMap(OFF_ON)]),
        tag(1167, "CustomSettingsZ6III", &[Format("undef[700]"), SubTable(&nikon_custom::SETTINGS_Z6III)]),
        tag(2212, "Language", &[Unknown, PrintMap(LANGUAGE_Z9)]),
        tag(2214, "TimeZone", &[PrintMap(TIME_ZONE_Z9)]),
        tag(2220, "MonitorBrightness", &[Unknown, PrintMap(MONITOR_BRIGHTNESS_Z9)]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ6IIIv2")
};

pub static RELEASE_MODE_Z7: Names = &[
    (0, "Continuous Low"),
    (1, "Continuous High"),
    (2, "Continuous High (Extended)"),
    (4, "Timer"),
    (5, "Single Frame"),
];

pub static MOVIE_FRAME_RATE_Z7: Names = &[
    (0, "120p"),
    (1, "100p"),
    (2, "60p"),
    (3, "50p"),
    (4, "30p"),
    (5, "25p"),
    (6, "24p"),
];

pub static ISO_AUTO_HI_LIMIT_Z7: Names = &[
    (0, "ISO 64"),
    (1, "ISO 80"),
    (2, "ISO 100"),
    (3, "ISO 125"),
    (4, "ISO 160"),
    (5, "ISO 200"),
    (6, "ISO 250"),
    (7, "ISO 320"),
    (8, "ISO 400"),
    (9, "ISO 500"),
    (10, "ISO 640"),
    (11, "ISO 800"),
    (12, "ISO 1000"),
    (13, "ISO 1250"),
    (14, "ISO 1600"),
    (15, "ISO 2000"),
    (16, "ISO 2500"),
    (17, "ISO 3200"),
    (18, "ISO 4000"),
    (19, "ISO 5000"),
    (20, "ISO 6400"),
    (21, "ISO 8000"),
    (22, "ISO 10000"),
    (23, "ISO 12800"),
    (24, "ISO 16000"),
    (25, "ISO 20000"),
    (26, "ISO 25600"),
    (27, "ISO Hi 0.3"),
    (28, "ISO Hi 0.7"),
    (29, "ISO Hi 1.0"),
    (32, "ISO Hi 2.0"),
];

pub static ACTIVE_D_LIGHTING_Z7: Names = &[(0, "Off"), (2, "Low"), (3, "Normal"), (4, "High"), (5, "Extra High")];

pub static OFF_LOW_NORMAL_HIGH_Z7: Names = &[(0, "Off"), (1, "Low"), (2, "Normal"), (3, "High")];

pub static FOCUS_MODE_Z7: Names = &[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (4, "AF-F")];

pub static MENU_SETTINGS_Z7II: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(90), id(176), id(180), id(328), id(352), id(858)],
    tags: &[
        tag(90, "SingleFrame", &[RawConv(|v, cx| cx.keep("SingleFrame", v))]),
        tag(92, "ReleaseMode", &[
            ValueConv(|v, cx| if cx.get("SingleFrame") == 0 { 5.into() } else { v.clone() }),
            PrintMap(RELEASE_MODE_Z7),
        ]),
        tag(160, "IntervalDurationHours", &[Format("int32u")]),
        tag(164, "IntervalDurationMinutes", &[Format("int32u")]),
        tag(168, "IntervalDurationSeconds", &[Format("int32u")]),
        tag(176, "Intervals", &[Format("int32u"), RawConv(|v, cx| cx.keep("IntervalShootingIntervals", v))]),
        tag(180, "ShotsPerInterval", &[
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingShotsPerInterval", v)),
        ]),
        tag(184, "IntervalExposureSmoothing", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(186, "IntervalPriority", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(220, "FocusShiftNumberShots", &[]),
        tag(224, "FocusShiftStepWidth", &[]),
        tag(228, "FocusShiftInterval", &[PrintConv(|v, _| {
            if v == 1 { "1 Second".into() } else { sprintf!("%.0f Seconds", v) }
        })]),
        tag(232, "FocusShiftExposureLock", &[PrintMap(OFF_ON)]),
        tag(322, "DiffractionCompensation", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(323, "AutoDistortionControl", &[Format("int8u"), PrintMap(OFF_ON)]),
        tag(326, "NikonMeteringMode", &[PrintMap(METERING_MODE_Z7)]),
        tag(328, "FlashControlMode", &[
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE_Z7),
        ]),
        tag(334, "FlashGNDistance", &[
            Condition(|cx| cx.get("FlashControlMode") == 2),
            Unknown,
            ValueConv(|v, _| v + 3),
            PrintMap(FLASH_GN_DISTANCE),
        ]),
        tag(338, "FlashOutput", &[
            Condition(|cx| cx.get("FlashControlMode") >= 3),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(346, "FlashWirelessOption", &[Unknown, PrintMap(FLASH_WIRELESS_OPTION_Z7)]),
        tag(348, "FlashRemoteControl", &[Unknown, PrintMap(FLASH_REMOTE_CONTROL_Z7)]),
        tag(352, "FlashMasterControlMode", &[
            RawConv(|v, cx| cx.keep("FlashGroupOptionsMasterMode", v)),
            PrintMap(FLASH_GROUP_OPTIONS_MODE),
        ]),
        tag(354, "FlashMasterCompensation", &[
            Condition(|cx| cx.get("FlashGroupOptionsMasterMode") != 3),
            Unknown,
            Format("int8s"),
            ValueConv(|v, _| v / 6),
            ValueConvInv(|v, _| 6 * v),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(358, "FlashMasterOutput", &[
            Condition(|cx| cx.get("FlashGroupOptionsMasterMode") == 1),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(502, "MovieFrameSize", &[Unknown, PrintMap(MOVIE_FRAME_SIZE_Z9)]),
        tag(504, "MovieFrameRate", &[Unknown, PrintMap(MOVIE_FRAME_RATE_Z7)]),
        tag(506, "MovieSlowMotion", &[Unknown, PrintMap(MOVIE_SLOW_MOTION)]),
        tag(510, "MovieType", &[Unknown, PrintMap(&[(0, "MOV"), (1, "MP4")])]),
        tag(516, "MovieISOAutoManualMode", &[
            Condition(|cx| cx.model().starts_with("NIKON 7")),
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(568, "MovieActiveD-Lighting", &[Unknown, PrintMap(ACTIVE_D_LIGHTING_Z7)]),
        tag(572, "MovieHighISONoiseReduction", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(574, "MovieVignetteControl", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(576, "MovieVignetteControlSameAsPhoto", &[Unknown, PrintMap(NO_YES)]),
        tag(577, "MovieDiffractionCompensation", &[Unknown, PrintMap(OFF_ON)]),
        tag(578, "MovieAutoDistortionControl", &[Unknown, PrintMap(OFF_ON)]),
        tag(584, "MovieFocusMode", &[Unknown, PrintMap(FOCUS_MODE_Z7)]),
        tag(590, "MovieVibrationReduction", &[
            Unknown,
            PrintMap(&[(0, "Off"), (1, "On (Normal)"), (2, "On (Sport)")]),
        ]),
        tag(591, "MovieVibrationReductionSameAsPhoto", &[Unknown, PrintMap(NO_YES)]),
        tag(858, "HDMIOutputN-Log", &[
            Condition(|cx| cx.get("HDMIBitDepth").truthy() && cx.get("HDMIBitDepth") == 2),
            Unknown,
            RawConv(|v, cx| cx.keep("HDMIOutputNLog", v)),
            PrintMap(OFF_ON),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ7II")
};

pub static BANKS_Z9: Names = &[(0, "A"), (1, "B"), (2, "C"), (3, "D")];

pub static ISO_AUTO_SHUTTER_TIME_Z9: Lookup = Lookup {
    numbers: &[
        (-15, "Auto"),
        (-12, "15 s"),
        (-9, "8 s"),
        (-6, "4 s"),
        (-3, "2 s"),
        (0, "1 s"),
        (1, "1/1.3 s"),
        (2, "1/1.6 s"),
        (3, "1/2 s"),
        (4, "1/2.5 s"),
        (5, "1/3 s"),
        (6, "1/4 s"),
        (7, "1/5 s"),
        (8, "1/6 s"),
        (9, "1/8 s"),
        (10, "1/10 s"),
        (11, "1/13 s"),
        (12, "1/15 s"),
        (13, "1/20 s"),
        (14, "1/25 s"),
        (15, "1/30 s"),
        (16, "1/40 s"),
        (17, "1/50 s"),
        (18, "1/60 s"),
        (19, "1/80 s"),
        (20, "1/100 s"),
        (21, "1/120 s"),
        (22, "1/160 s"),
        (23, "1/200 s"),
        (24, "1/250 s"),
        (25, "1/320 s"),
        (26, "1/400 s"),
        (27, "1/500 s"),
        (28, "1/640 s"),
        (29, "1/800 s"),
        (30, "1/1000 s"),
        (31, "1/1250 s"),
        (32, "1/1600 s"),
        (33, "1/2000 s"),
        (34, "1/2500 s"),
        (35, "1/3200 s"),
        (36, "1/4000 s"),
        (37, "1/5000 s"),
        (38, "1/6400 s"),
        (39, "1/8000 s"),
        (40, "1/10000 s"),
        (41, "1/13000 s"),
        (42, "1/16000 s"),
    ],
    texts: &[("37.5", "1/6000 s"), ("40.5", "1/12000 s")],
    ..Lookup::EMPTY
};

pub static IMAGE_AREA_Z9B: Names = &[(0, "FX"), (1, "DX")];

pub static MOVIE_FLICKER_REDUCTION_Z9: Names = &[(0, "Auto"), (1, "50Hz"), (2, "60Hz")];

pub static MENU_SETTINGS_Z8: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(72), id(152), id(200), id(204), id(244), id(440), id(548), id(554), id(570), id(596), id(636)],
    tags: &[
        tag(72, "HighFrameRate", &[
            Hook(|cx| {
                if cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "02.10") {
                    cx.var_size += 4;
                }
            }),
            PrintMap(HIGH_FRAME_RATE_Z9),
        ]),
        tag(152, "MultipleExposureMode", &[
            RawConv(|v, cx| cx.keep("MultipleExposureMode", v)),
            PrintMap(MULTIPLE_EXPOSURE_MODE_Z9),
        ]),
        tag(154, "MultiExposureShots", &[Condition(|cx| cx.get("MultipleExposureMode") != 0)]),
        tag(184, "IntervalDurationHours", &[Condition(interval_duration_hours_condition), Format("int32u")]),
        tag(188, "IntervalDurationMinutes", &[Condition(interval_duration_hours_condition), Format("int32u")]),
        tag(192, "IntervalDurationSeconds", &[Condition(interval_duration_hours_condition), Format("int32u")]),
        tag(200, "Intervals", &[
            Condition(interval_duration_hours_condition),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingIntervals", v)),
        ]),
        tag(204, "ShotsPerInterval", &[
            Condition(interval_duration_hours_condition),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingShotsPerInterval", v)),
        ]),
        tag(208, "IntervalExposureSmoothing", &[
            Condition(interval_duration_hours_condition),
            Format("int8u"),
            PrintMap(OFF_ON),
        ]),
        tag(210, "IntervalPriority", &[
            Condition(interval_duration_hours_condition),
            Format("int8u"),
            PrintMap(OFF_ON),
        ]),
        tag(244, "FocusShiftNumberShots", &[
            Condition(focus_shift_number_shots_condition),
            RawConv(|v, cx| cx.keep("FocusShiftNumberShots", v)),
        ]),
        tag(248, "FocusShiftStepWidth", &[Condition(focus_shift_number_shots_condition)]),
        tag(252, "FocusShiftInterval", &[
            Condition(focus_shift_number_shots_condition),
            PrintConv(|v, _| if v == 1 { "1 Second".into() } else { sprintf!("%.0f Seconds", v) }),
        ]),
        tag(256, "FocusShiftExposureLock", &[
            Condition(focus_shift_number_shots_condition),
            Unknown,
            PrintMap(OFF_ON),
        ]),
        tag(286, "PhotoShootingMenuBank", &[PrintMap(BANKS_Z9)]),
        tag(288, "ExtendedMenuBanks", &[PrintMap(OFF_ON)]),
        tag(324, "PhotoShootingMenuBankImageArea", &[PrintMap(IMAGE_AREA_Z9)]),
        tag(338, "AutoISO", &[PrintMap(OFF_ON)]),
        tag(340, "ISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(342, "ISOAutoFlashLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(350, "ISOAutoShutterTime", &[
            Format("int16s"),
            ValueConv(|v, _| v / 8),
            PrintLookup(&ISO_AUTO_SHUTTER_TIME_Z9),
        ]),
        tag(432, "MovieVignetteControl", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(434, "DiffractionCompensation", &[PrintMap(OFF_ON)]),
        tag(436, "FlickerReductionShooting", &[PrintMap(OFF_ON)]),
        tag(440, "FlashControlMode", &[
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE_Z7),
        ]),
        tag(548, "AFAreaMode", &[RawConv(|v, cx| cx.keep("AFAreaMode", v)), PrintMap(AF_AREA_MODE_Z9)]),
        tag(550, "VRMode", &[PrintMap(VR_MODE_Z9)]),
        tag(554, "BracketSet", &[RawConv(|v, cx| cx.keep("BracketSet", v)), PrintMap(BRACKET_SET_Z9)]),
        tag(556, "BracketProgram", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_PROGRAM_Z9)]),
        tag(558, "BracketIncrement", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_INCREMENT_Z9)]),
        tag(570, "HDR", &[RawConv(|v, cx| cx.keep("HDR", v)), PrintMap(MULTIPLE_EXPOSURE_MODE_Z9)]),
        tag(576, "SecondarySlotFunction", &[PrintMap(SECONDARY_SLOT_FUNCTION_Z9)]),
        tag(582, "HDRLevel", &[Condition(|cx| cx.get("HDR") != "0"), PrintMap(HDR_LEVEL_Z8)]),
        tag(586, "Slot2JpgSize", &[
            Unknown,
            PrintMap(&[(0, "Large (8256x5504)"), (1, "Medium (6192x4128)"), (2, "Small (4128x2752)")]),
        ]),
        tag(592, "DXCropAlert", &[PrintMap(OFF_ON)]),
        tag(594, "SubjectDetection", &[PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(596, "DynamicAFAreaSize", &[
            Condition(|cx| cx.get("AFAreaMode") == 2),
            RawConv(|v, cx| cx.keep("DynamicAFAreaSize", v)),
            PrintMap(DYNAMIC_AF_AREA_MODES_Z9),
        ]),
        tag(618, "ToneMap", &[Unknown, PrintMap(&[(0, "SDR"), (1, "HLG")])]),
        tag(622, "PortraitImpressionBalance", &[PrintMap(PORTRAIT_IMPRESSION_BALANCE_Z8)]),
        tag(636, "HighFrequencyFlickerReduction", &[
            Hook(|cx| {
                if cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "03.00") {
                    cx.var_size += 4;
                }
            }),
            PrintMap(OFF_ON),
        ]),
        tag(730, "MovieImageArea", &[Unknown, Mask(0x1), PrintMap(IMAGE_AREA_Z9B)]),
        tag(740, "MovieType", &[Unknown, PrintMap(MOVIE_TYPE_Z9)]),
        tag(742, "MovieISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(744, "MovieISOAutoControlManualMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(746, "MovieISOAutoManualMode", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(820, "MovieActiveD-Lighting", &[Unknown, PrintMap(ACTIVE_D_LIGHTING_Z7)]),
        tag(822, "MovieHighISONoiseReduction", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(828, "MovieFlickerReduction", &[PrintMap(MOVIE_FLICKER_REDUCTION_Z9)]),
        tag(830, "MovieMeteringMode", &[Unknown, PrintMap(METERING_MODE_Z7)]),
        tag(832, "MovieFocusMode", &[Unknown, PrintMap(FOCUS_MODE_Z7)]),
        tag(834, "MovieAFAreaMode", &[PrintMap(AF_AREA_MODE_Z9)]),
        tag(836, "MovieVRMode", &[Unknown, PrintMap(VR_MODE_Z9)]),
        tag(840, "MovieElectronicVR", &[Unknown, PrintMap(OFF_ON)]),
        tag(842, "MovieSoundRecording", &[Unknown, PrintMap(&[(0, "Off"), (1, "Auto"), (2, "Manual")])]),
        tag(844, "MicrophoneSensitivity", &[Unknown]),
        tag(846, "MicrophoneAttenuator", &[Unknown, PrintMap(OFF_ON)]),
        tag(848, "MicrophoneFrequencyResponse", &[Unknown, PrintMap(&[(0, "Wide Range"), (1, "Vocal Range")])]),
        tag(850, "WindNoiseReduction", &[Unknown, PrintMap(OFF_ON)]),
        tag(882, "MovieFrameSize", &[Unknown, PrintMap(MOVIE_FRAME_SIZE_Z9)]),
        tag(884, "MovieFrameRate", &[Unknown, PrintMap(MOVIE_FRAME_RATE_Z7)]),
        tag(886, "MicrophoneJackPower", &[Unknown, PrintMap(OFF_ON)]),
        tag(887, "MovieDXCropAlert", &[Unknown, PrintMap(OFF_ON)]),
        tag(888, "MovieSubjectDetection", &[Unknown, PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(896, "MovieHighResZoom", &[Unknown, PrintMap(OFF_ON)]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ8")
};

pub static NON_CPU_LENS_APERTURE_Z8: Names = &[
    (12, "f/1.2"),
    (24, "f/1.4"),
    (40, "f/1.8"),
    (48, "f/2.0"),
    (64, "f/2.5"),
    (72, "f/2.8"),
    (84, "f/3.3"),
    (88, "f/3.5"),
    (96, "f/4.0"),
    (104, "f/4.5"),
    (112, "f/5.0"),
    (120, "f/5.6"),
    (128, "f/6.3"),
    (136, "f/7.1"),
    (144, "f/8"),
    (156, "f/9.5"),
    (168, "f/11"),
    (180, "f/13"),
    (188, "f/15"),
    (192, "f/16"),
    (204, "f/19"),
    (216, "f/22"),
    (313, "N/A"),
];

pub static HDMI_OUTPUT_RESOLUTION_Z9: Names = &[
    (0, "Auto"),
    (1, "4320p"),
    (2, "2160p"),
    (3, "1080p"),
    (4, "1080i"),
    (5, "720p"),
];

pub static MENU_SETTINGS_Z8V1: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0), id(943)],
    tags: &[
        tag(0, "MenuSettingsZ8", &[Format("undef[943]"), SubTable(&MENU_SETTINGS_Z8)]),
        tag(943, "CustomSettingsZ8", &[Format("undef[730]"), SubTable(&nikon_custom::SETTINGS_Z8)]),
        tag(1684, "TimeZone", &[PrintMap(TIME_ZONE_Z9)]),
        tag(1690, "MonitorBrightness", &[Unknown, PrintMap(MONITOR_BRIGHTNESS_Z9)]),
        tag(1698, "Language", &[Unknown, PrintMap(LANGUAGE_Z9)]),
        tag(1712, "AFFineTune", &[Unknown, PrintMap(OFF_ON)]),
        tag(1716, "NonCPULens1FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1718, "NonCPULens2FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1720, "NonCPULens3FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1722, "NonCPULens4FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1724, "NonCPULens5FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1726, "NonCPULens6FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1728, "NonCPULens7FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1730, "NonCPULens8FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1732, "NonCPULens9FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1734, "NonCPULens10FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1736, "NonCPULens11FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1738, "NonCPULens12FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1740, "NonCPULens13FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1742, "NonCPULens14FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1744, "NonCPULens15FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1746, "NonCPULens16FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1748, "NonCPULens17FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1750, "NonCPULens18FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1752, "NonCPULens19FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1754, "NonCPULens20FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1756, "NonCPULens1MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1758, "NonCPULens2MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1760, "NonCPULens3MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1762, "NonCPULens4MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1764, "NonCPULens5MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1766, "NonCPULens6MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1768, "NonCPULens7MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1770, "NonCPULens8MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1772, "NonCPULens9MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1774, "NonCPULens10MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1776, "NonCPULens11MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1778, "NonCPULens12MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1780, "NonCPULens13MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1782, "NonCPULens14MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1784, "NonCPULens15MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1786, "NonCPULens16MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1788, "NonCPULens17MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1790, "NonCPULens18MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1792, "NonCPULens19MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1794, "NonCPULens20MaxAperture", &[Unknown, Format("int16u"), PrintMap(NON_CPU_LENS_APERTURE_Z8)]),
        tag(1808, "HDMIOutputResolution", &[PrintMap(HDMI_OUTPUT_RESOLUTION_Z9)]),
        tag(1826, "AirplaneMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1827, "EmptySlotRelease", &[Unknown, PrintMap(&[(0, "Disable Release"), (1, "Enable Release")])]),
        tag(1862, "EnergySavingMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1890, "USBPowerDelivery", &[Unknown, PrintMap(OFF_ON)]),
        tag(1899, "SensorShield", &[Unknown, PrintMap(&[(0, "Stays Open"), (1, "Closes")])]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ8v1")
};

pub static PIXEL_SHIFT_DELAY: Names = &[(0, "Off"), (1, "1 s"), (2, "2 s"), (3, "3 s"), (4, "5 s"), (5, "10 s")];

pub static PLAYBACK_BUTTON: Names = &[
    (0, "None"),
    (1, "Preview"),
    (3, "FV Lock"),
    (4, "AE/AF Lock"),
    (5, "AE Lock Only"),
    (6, "AE Lock (reset on release)"),
    (7, "AE Lock (hold)"),
    (8, "AF Lock Only"),
    (9, "AF-On"),
    (10, "Flash Disable/Enable"),
    (11, "Bracketing Burst"),
    (12, "+NEF(RAW)"),
    (18, "Virtual Horizon"),
    (19, "Synchronized Release"),
    (20, "My Menu"),
    (21, "My Menu Top Item"),
    (22, "Playback"),
    (23, "Rating"),
    (24, "Protect"),
    (25, "Zoom"),
    (26, "Focus Peaking"),
    (27, "Flash Mode/Compensation"),
    (28, "Image Area"),
    (30, "Non-CPU Lens"),
    (31, "Active-D Lighting"),
    (32, "Exposure Delay Mode"),
    (33, "1 Stop Speed/Aperture"),
    (34, "White Balance"),
    (35, "Metering"),
    (36, "Auto Bracketing"),
    (37, "Multiple Exposure"),
    (38, "HDR Overlay"),
    (39, "Picture Control"),
    (40, "Quality"),
    (41, "Focus Mode/AF AreaMode"),
    (42, "Select Center Focus Point"),
    (44, "Record Movie"),
    (45, "Thumbnail On/Off"),
    (46, "View Histograms"),
    (47, "Choose Folder"),
    (48, "Power Aperture (Open)"),
    (49, "Power Aperture (Close)"),
    (52, "Microphone Sensitivity"),
    (53, "Release Mode"),
    (57, "Preset Focus Point"),
    (58, "AE/AWB Lock (hold)"),
    (59, "AF-AreaMode"),
    (60, "AF-AreaMode + AF-On"),
    (61, "Recall Shooting Functions"),
    (64, "Filtered Playback"),
    (65, "Same as AF-On"),
    (66, "Voice Memo"),
    (70, "Photo Shooting Bank"),
    (71, "ISO"),
    (72, "Shooting Mode"),
    (73, "Exposure Compensation"),
    (76, "Silent Mode"),
    (78, "LiveView Information"),
    (79, "AWB Lock (hold)"),
    (80, "Grid Display"),
    (81, "Starlight View"),
    (82, "Select To Send (PC)"),
    (83, "Select To Send (FTP)"),
    (84, "Pattern Tone Range"),
    (85, "Control Lock"),
    (86, "Save Focus Position"),
    (87, "Recall Focus Position"),
    (88, "Recall Shooting Functions (Hold)"),
    (89, "Set Picture Control (HLG)"),
    (90, "Skin Softening"),
    (91, "Portrait Impression Balance"),
    (92, "Fast AF-On"),
    (97, "High Frequency Flicker Reduction"),
    (98, "Switch FX/DX"),
    (99, "View Mode (Photo LV)"),
    (100, "Photo Flicker Reduction"),
    (101, "Filtered Playback (Select Criteria)"),
    (103, "Start Series Playback"),
    (104, "View Assist"),
    (105, "Hi-Res Zoom+"),
    (106, "Hi-Res Zoom-"),
    (108, "Override Other Cameras"),
    (109, "DISP - Cycle Information Display (shooting)"),
    (110, "DISP - Cycle Information Display (playback)"),
    (111, "Resume Shooting"),
    (112, "Switch Eyes"),
    (113, "Power Zoom +"),
    (114, "Power Zoom -"),
    (115, "Delete"),
    (116, "Pixel Shift Shooting"),
    (117, "Cycle AF-area Mode"),
    (119, "Focus Limiter"),
    (120, "Jump to Source Image"),
    (121, "Raw Processing (Current)"),
    (122, "Raw Processing (Multiple)"),
    (123, "Trim"),
    (124, "Resize (Current)"),
    (125, "Resize (Multiple)"),
    (126, "D-Lighting"),
    (127, "Straighten"),
    (128, "Distortion Control"),
    (129, "Perspective Control"),
    (130, "Monochrome"),
    (131, "Overlay (Add)"),
    (132, "Lighten"),
    (133, "Darken"),
    (134, "Motion Blend"),
    (135, "Cycle Monitor Mode"),
];

pub static MENU_SETTINGS_Z8V2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0), id(2046)],
    is_sub_dir: &[id(0), id(943)],
    tags: &[
        tag(0, "MenuSettingsZ8", &[
            Format("undef[943]"),
            SubTable(&MENU_SETTINGS_Z8),
            Hook(|cx| {
                if cx.get("FirmwareVersion").truthy() {
                    if cx.get("FirmwareVersion").starts_with("02.10") {
                        cx.var_size += 4;
                    } else if text_ge(cx.get("FirmwareVersion"), "03.0") {
                        cx.var_size += 8;
                    }
                }
            }),
        ]),
        tag(943, "CustomSettingsZ8", &[Format("undef[755]"), SubTable(&nikon_custom::SETTINGS_Z8)]),
        tag(1698, "Language", &[Unknown, PrintMap(LANGUAGE_Z9)]),
        tag(1700, "TimeZone", &[PrintMap(TIME_ZONE_Z9)]),
        tag(1706, "MonitorBrightness", &[Unknown, PrintMap(MONITOR_BRIGHTNESS_Z9)]),
        tag(1728, "AFFineTune", &[Unknown, PrintMap(OFF_ON)]),
        tag(1732, "NonCPULens1FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1734, "NonCPULens2FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1736, "NonCPULens3FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1738, "NonCPULens4FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1740, "NonCPULens5FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1742, "NonCPULens6FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1744, "NonCPULens7FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1746, "NonCPULens8FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1748, "NonCPULens9FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1750, "NonCPULens10FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1752, "NonCPULens11FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1754, "NonCPULens12FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1756, "NonCPULens13FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1758, "NonCPULens14FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1760, "NonCPULens15FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1762, "NonCPULens16FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1764, "NonCPULens17FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1766, "NonCPULens18FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1768, "NonCPULens19FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1770, "NonCPULens20FocalLength", &[
            Unknown,
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1812, "NonCPULens1MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1816, "NonCPULens2MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1820, "NonCPULens3MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1824, "NonCPULens4MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1828, "NonCPULens5MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1832, "NonCPULens6MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1836, "NonCPULens7MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1840, "NonCPULens8MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1844, "NonCPULens9MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1848, "NonCPULens10MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1852, "NonCPULens11MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1856, "NonCPULens12MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1860, "NonCPULens13MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1864, "NonCPULens14MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1868, "NonCPULens15MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1872, "NonCPULens16MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1876, "NonCPULens17MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1880, "NonCPULens18MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1884, "NonCPULens19MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1888, "NonCPULens20MaxAperture", &[
            Unknown,
            Format("int32u"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 100)),
        ]),
        tag(1904, "HDMIOutputResolution", &[PrintMap(HDMI_OUTPUT_RESOLUTION_Z9)]),
        tag(1922, "AirplaneMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1923, "EmptySlotRelease", &[Unknown, PrintMap(&[(0, "Disable Release"), (1, "Enable Release")])]),
        tag(1958, "EnergySavingMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1986, "USBPowerDelivery", &[Unknown, PrintMap(OFF_ON)]),
        tag(1995, "SensorShield", &[Unknown, PrintMap(&[(0, "Stays Open"), (1, "Closes")])]),
        tag(2046, "PixelShiftShooting", &[
            RawConv(|v, cx| cx.keep("PixelShiftShooting", v)),
            PrintMap(MULTIPLE_EXPOSURE_MODE_Z9),
        ]),
        tag(2048, "PixelShiftNumberShots", &[
            Condition(|cx| cx.get("PixelShiftShooting") > 0),
            PrintMap(PIXEL_SHIFT_NUMBER_SHOTS),
        ]),
        tag(2050, "PixelShiftDelay", &[
            Condition(|cx| cx.get("PixelShiftShooting") > 0),
            PrintMap(PIXEL_SHIFT_DELAY),
        ]),
        tag(2052, "PlaybackButton", &[PrintMap(&[
            (0, "None"),
            (1, "Preview"),
            (3, "FV Lock"),
            (4, "AE/AF Lock"),
            (5, "AE Lock Only"),
            (6, "AE Lock (reset on release)"),
            (7, "AE Lock (hold)"),
            (8, "AF Lock Only"),
            (9, "AF-On"),
            (10, "Flash Disable/Enable"),
            (11, "Bracketing Burst"),
            (12, "+NEF(RAW)"),
            (18, "Virtual Horizon"),
            (19, "Synchronized Release"),
            (20, "My Menu"),
            (21, "My Menu Top Item"),
            (22, "Playback"),
            (23, "Rating"),
            (24, "Protect"),
            (25, "Zoom"),
            (26, "Focus Peaking"),
            (27, "Flash Mode/Compensation"),
            (28, "Image Area"),
            (30, "Non-CPU Lens"),
            (31, "Active-D Lighting"),
            (32, "Exposure Delay Mode"),
            (33, "1 Stop Speed/Aperture"),
            (34, "White Balance"),
            (35, "Metering"),
            (36, "Auto Bracketing"),
            (37, "Multiple Exposure"),
            (38, "HDR Overlay"),
            (39, "Picture Control"),
            (40, "Quality"),
            (41, "Focus Mode/AF AreaMode"),
            (42, "Select Center Focus Point"),
            (44, "Record Movie"),
            (45, "Thumbnail On/Off"),
            (46, "View Histograms"),
            (47, "Choose Folder"),
            (48, "Power Aperture (Open)"),
            (49, "Power Aperture (Close)"),
            (52, "Microphone Sensitivity"),
            (53, "Release Mode"),
            (57, "Preset Focus Point"),
            (58, "AE/AWB Lock (hold)"),
            (59, "AF-AreaMode"),
            (60, "AF-AreaMode + AF-On"),
            (61, "Recall Shooting Functions"),
            (64, "Filtered Playback"),
            (65, "Same as AF-On"),
            (66, "Voice Memo"),
            (70, "Photo Shooting Bank"),
            (71, "ISO"),
            (72, "Shooting Mode"),
            (73, "Exposure Compensation"),
            (76, "Silent Mode"),
            (78, "LiveView Information"),
            (79, "AWB Lock (hold)"),
            (80, "Grid Display"),
            (81, "Starlight View"),
            (82, "Select To Send (PC)"),
            (83, "Select To Send (FTP)"),
            (84, "Pattern Tone Range"),
            (85, "Control Lock"),
            (86, "Save Focus Position"),
            (87, "Recall Focus Position"),
            (88, "Recall Shooting Functions (Hold)"),
            (89, "Set Picture Control (HLG)"),
            (90, "Skin Softening"),
            (91, "Portrait Impression Balance"),
            (92, "Fast AF-On"),
            (97, "High Frequency Flicker Reduction"),
            (98, "Switch FX/DX"),
            (99, "View Mode (Photo LV)"),
            (100, "Photo Flicker Reduction"),
            (101, "Filtered Playback (Select Criteria)"),
            (103, "Start Series Playback"),
            (104, "View Assist"),
            (105, "Hi-Res Zoom+"),
            (106, "Hi-Res Zoom-"),
            (108, "Override Other Cameras"),
            (109, "DISP - Cycle Information Display (shooting)"),
            (110, "DISP - Cycle Information Display (playback)"),
            (111, "Resume Shooting"),
            (112, "Switch Eyes"),
            (113, "Power Zoom +"),
            (114, "Power Zoom -"),
            (115, "Delete"),
            (116, "Pixel Shift Shooting"),
            (117, "Cycle AF-area Mode"),
            (119, "Focus Limiter"),
            (120, "Jump to Source Image"),
            (121, "Raw Processing (Current)"),
            (122, "Raw Processing (Multiple)"),
            (123, "Trim"),
            (124, "Resize (Current)"),
            (125, "Resize (Multiple)"),
            (126, "D-Lighting"),
            (127, "Straighten"),
            (128, "Distortion Control"),
            (129, "Perspective Control"),
            (130, "Monochrome"),
            (131, "Overlay (Add)"),
            (132, "Lighten"),
            (133, "Darken"),
            (134, "Motion Blend"),
            (135, "Cycle Monitor Mode"),
        ])]),
        tag(2054, "WBButton", &[PrintMap(PLAYBACK_BUTTON)]),
        tag(2056, "BracketButton", &[PrintMap(PLAYBACK_BUTTON)]),
        tag(2058, "LensFunc1ButtonPlaybackMode", &[PrintMap(PLAYBACK_BUTTON)]),
        tag(2060, "LensFunc2ButtonPlaybackMode", &[PrintMap(PLAYBACK_BUTTON)]),
        tag(2062, "PlaybackButtonPlaybackMode", &[PrintMap(PLAYBACK_BUTTON)]),
        tag(2064, "BracketButtonPlaybackMode", &[PrintMap(PLAYBACK_BUTTON)]),
        tag(2206, "MaximumApertureLV", &[Unknown, PrintMap(OFF_ON)]),
        tag(2208, "ReleaseModeButton", &[PrintMap(PLAYBACK_BUTTON)]),
        tag(2216, "ReleaseModeButtonPlaybackMode", &[PrintMap(PLAYBACK_BUTTON)]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ8v2")
};

pub static MOVIE_TONE_MAP_Z9: Names = &[(0, "SDR"), (1, "HLG"), (2, "N-Log")];

pub static MENU_SETTINGS_Z9: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(140), id(188), id(192), id(232), id(308), id(424), id(528), id(534), id(576)],
    is_sub_dir: &[id(799)],
    tags: &[
        tag(140, "MultipleExposureMode", &[
            RawConv(|v, cx| cx.keep("MultipleExposureMode", v)),
            PrintMap(MULTIPLE_EXPOSURE_MODE_Z9),
        ]),
        tag(142, "MultiExposureShots", &[Condition(|cx| cx.get("MultipleExposureMode") != 0)]),
        tag(188, "Intervals", &[
            Condition(interval_duration_hours_condition),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingIntervals", v)),
        ]),
        tag(192, "ShotsPerInterval", &[
            Condition(interval_duration_hours_condition),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingShotsPerInterval", v)),
        ]),
        tag(232, "FocusShiftNumberShots", &[
            Condition(focus_shift_number_shots_condition),
            RawConv(|v, cx| cx.keep("FocusShiftNumberShots", v)),
        ]),
        tag(236, "FocusShiftStepWidth", &[Condition(focus_shift_number_shots_condition)]),
        tag(240, "FocusShiftInterval", &[
            Condition(focus_shift_number_shots_condition),
            PrintConv(|v, _| if v == 1 { "1 Second".into() } else { sprintf!("%.0f Seconds", v) }),
        ]),
        tag(244, "FocusShiftExposureLock", &[
            Condition(focus_shift_number_shots_condition),
            Unknown,
            PrintMap(OFF_ON),
        ]),
        tag(274, "PhotoShootingMenuBank", &[PrintMap(BANKS_Z9)]),
        tag(276, "ExtendedMenuBanks", &[PrintMap(OFF_ON)]),
        tag(308, "PhotoShootingMenuBankImageArea", &[
            RawConv(|v, cx| cx.keep("ImageArea", v)),
            PrintMap(IMAGE_AREA_Z9),
        ]),
        tag(322, "AutoISO", &[PrintMap(OFF_ON)]),
        tag(324, "ISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(326, "ISOAutoFlashLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(334, "ISOAutoShutterTime", &[
            Format("int16s"),
            ValueConv(|v, _| v / 8),
            PrintLookup(&ISO_AUTO_SHUTTER_TIME_Z9),
        ]),
        tag(416, "MovieVignetteControl", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(418, "DiffractionCompensation", &[PrintMap(OFF_ON)]),
        tag(420, "FlickerReductionShooting", &[PrintMap(OFF_ON)]),
        tag(424, "FlashControlMode", &[
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE_Z7),
        ]),
        tag(426, "FlashMasterCompensation", &[
            Unknown,
            Format("int8s"),
            ValueConv(|v, _| v / 6),
            ValueConvInv(|v, _| 6 * v),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(430, "FlashGNDistance", &[
            Condition(|cx| cx.get("FlashControlMode") == 2),
            Unknown,
            ValueConv(|v, _| v + 3),
            PrintMap(FLASH_GN_DISTANCE),
        ]),
        tag(434, "FlashOutput", &[
            Condition(|cx| cx.get("FlashControlMode") >= 3),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(444, "FlashRemoteControl", &[Unknown, PrintMap(FLASH_REMOTE_CONTROL_Z7)]),
        tag(456, "FlashWirelessOption", &[Unknown, PrintMap(FLASH_WIRELESS_OPTION_Z7)]),
        tag(528, "AFAreaMode", &[RawConv(|v, cx| cx.keep("AFAreaMode", v)), PrintMap(AF_AREA_MODE_Z9)]),
        tag(530, "VRMode", &[PrintMap(VR_MODE_Z9)]),
        tag(534, "BracketSet", &[RawConv(|v, cx| cx.keep("BracketSet", v)), PrintMap(BRACKET_SET_Z9)]),
        tag(536, "BracketProgram", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_PROGRAM_Z9)]),
        tag(538, "BracketIncrement", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_INCREMENT_Z9)]),
        tag(556, "SecondarySlotFunction", &[PrintMap(SECONDARY_SLOT_FUNCTION_Z9)]),
        tag(572, "DXCropAlert", &[PrintMap(OFF_ON)]),
        tag(574, "SubjectDetection", &[PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(576, "DynamicAFAreaSize", &[
            Condition(|cx| cx.get("AFAreaMode") == 2),
            RawConv(|v, cx| cx.keep("DynamicAFAreaSize", v)),
            PrintMap(DYNAMIC_AF_AREA_MODES_Z9),
        ]),
        tag(604, "MovieImageArea", &[Unknown, Mask(0x1), PrintMap(IMAGE_AREA_Z9B)]),
        tag(614, "MovieType", &[Unknown, PrintMap(MOVIE_TYPE_Z9)]),
        tag(616, "MovieISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(618, "MovieISOAutoControlManualMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(620, "MovieISOAutoManualMode", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(696, "MovieActiveD-Lighting", &[Unknown, PrintMap(ACTIVE_D_LIGHTING_Z7)]),
        tag(698, "MovieHighISONoiseReduction", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(704, "MovieFlickerReduction", &[PrintMap(MOVIE_FLICKER_REDUCTION_Z9)]),
        tag(706, "MovieMeteringMode", &[Unknown, PrintMap(METERING_MODE_Z7)]),
        tag(708, "MovieFocusMode", &[Unknown, PrintMap(FOCUS_MODE_Z7)]),
        tag(710, "MovieAFAreaMode", &[PrintMap(AF_AREA_MODE_Z9)]),
        tag(712, "MovieVRMode", &[Unknown, PrintMap(VR_MODE_Z9)]),
        tag(716, "MovieElectronicVR", &[Unknown, PrintMap(OFF_ON)]),
        tag(718, "MovieSoundRecording", &[Unknown, PrintMap(&[(0, "Off"), (1, "Auto"), (2, "Manual")])]),
        tag(720, "MicrophoneSensitivity", &[Unknown]),
        tag(722, "MicrophoneAttenuator", &[Unknown, PrintMap(OFF_ON)]),
        tag(724, "MicrophoneFrequencyResponse", &[Unknown, PrintMap(&[(0, "Wide Range"), (1, "Vocal Range")])]),
        tag(726, "WindNoiseReduction", &[Unknown, PrintMap(OFF_ON)]),
        tag(748, "MovieToneMap", &[Unknown, PrintMap(MOVIE_TONE_MAP_Z9)]),
        tag(754, "MovieFrameSize", &[Unknown, PrintMap(MOVIE_FRAME_SIZE_Z9)]),
        tag(756, "MovieFrameRate", &[Unknown, PrintMap(MOVIE_FRAME_RATE_Z7)]),
        tag(762, "MicrophoneJackPower", &[Unknown, PrintMap(OFF_ON)]),
        tag(763, "MovieDXCropAlert", &[Unknown, PrintMap(OFF_ON)]),
        tag(764, "MovieSubjectDetection", &[Unknown, PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(799, "CustomSettingsZ9", &[Format("undef[608]"), SubTable(&nikon_custom::SETTINGS_Z9)]),
        tag(1426, "Language", &[Unknown, PrintMap(LANGUAGE_Z9)]),
        tag(1428, "TimeZone", &[PrintMap(TIME_ZONE_Z9)]),
        tag(1434, "MonitorBrightness", &[Unknown, ValueConv(|v, _| v - 5)]),
        tag(1456, "AFFineTune", &[Unknown, PrintMap(OFF_ON)]),
        tag(1552, "HDMIOutputResolution", &[PrintMap(HDMI_OUTPUT_RESOLUTION_Z9)]),
        tag(1565, "SetClockFromLocationData", &[Unknown, PrintMap(OFF_ON)]),
        tag(1572, "AirplaneMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1573, "EmptySlotRelease", &[Unknown, PrintMap(&[(0, "Disable Release"), (1, "Enable Release")])]),
        tag(1608, "EnergySavingMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1632, "RecordLocationData", &[Unknown, PrintMap(OFF_ON)]),
        tag(1636, "USBPowerDelivery", &[Unknown, PrintMap(OFF_ON)]),
        tag(1645, "SensorShield", &[Unknown, PrintMap(&[(0, "Stays Open"), (1, "Closes")])]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ9")
};

pub static MENU_SETTINGS_Z9V3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(154), id(204), id(208), id(248), id(328), id(444), id(548), id(554), id(596)],
    is_sub_dir: &[id(847)],
    tags: &[
        tag(72, "HighFrameRate", &[PrintMap(HIGH_FRAME_RATE_Z9)]),
        tag(154, "MultipleExposureMode", &[
            RawConv(|v, cx| cx.keep("MultipleExposureMode", v)),
            PrintMap(MULTIPLE_EXPOSURE_MODE_Z9),
        ]),
        tag(156, "MultiExposureShots", &[Condition(|cx| cx.get("MultipleExposureMode") != 0)]),
        tag(204, "Intervals", &[
            Condition(interval_duration_hours_condition),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingIntervals", v)),
        ]),
        tag(208, "ShotsPerInterval", &[
            Condition(interval_duration_hours_condition),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingShotsPerInterval", v)),
        ]),
        tag(248, "FocusShiftNumberShots", &[
            Condition(focus_shift_number_shots_condition),
            RawConv(|v, cx| cx.keep("FocusShiftNumberShots", v)),
        ]),
        tag(252, "FocusShiftStepWidth", &[Condition(focus_shift_number_shots_condition)]),
        tag(256, "FocusShiftInterval", &[
            Condition(focus_shift_number_shots_condition),
            PrintConv(|v, _| if v == 1 { "1 Second".into() } else { sprintf!("%.0f Seconds", v) }),
        ]),
        tag(260, "FocusShiftExposureLock", &[
            Condition(focus_shift_number_shots_condition),
            Unknown,
            PrintMap(OFF_ON),
        ]),
        tag(290, "PhotoShootingMenuBank", &[PrintMap(BANKS_Z9)]),
        tag(292, "ExtendedMenuBanks", &[PrintMap(OFF_ON)]),
        tag(328, "PhotoShootingMenuBankImageArea", &[
            RawConv(|v, cx| cx.keep("ImageArea", v)),
            PrintMap(IMAGE_AREA_Z9),
        ]),
        tag(342, "AutoISO", &[PrintMap(OFF_ON)]),
        tag(344, "ISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(346, "ISOAutoFlashLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(354, "ISOAutoShutterTime", &[
            Format("int16s"),
            ValueConv(|v, _| v / 8),
            PrintLookup(&ISO_AUTO_SHUTTER_TIME_Z9),
        ]),
        tag(436, "MovieVignetteControl", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(438, "DiffractionCompensation", &[PrintMap(OFF_ON)]),
        tag(440, "FlickerReductionShooting", &[PrintMap(OFF_ON)]),
        tag(444, "FlashControlMode", &[
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE_Z7),
        ]),
        tag(446, "FlashMasterCompensation", &[
            Unknown,
            Format("int8s"),
            ValueConv(|v, _| v / 6),
            ValueConvInv(|v, _| 6 * v),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(450, "FlashGNDistance", &[
            Condition(|cx| cx.get("FlashControlMode") == 2),
            Unknown,
            ValueConv(|v, _| v + 3),
            PrintMap(FLASH_GN_DISTANCE),
        ]),
        tag(454, "FlashOutput", &[
            Condition(|cx| cx.get("FlashControlMode") >= 3),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(548, "AFAreaMode", &[RawConv(|v, cx| cx.keep("AFAreaMode", v)), PrintMap(AF_AREA_MODE_Z9)]),
        tag(550, "VRMode", &[PrintMap(VR_MODE_Z9)]),
        tag(554, "BracketSet", &[RawConv(|v, cx| cx.keep("BracketSet", v)), PrintMap(BRACKET_SET_Z9)]),
        tag(556, "BracketProgram", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_PROGRAM_Z9)]),
        tag(558, "BracketIncrement", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_INCREMENT_Z9)]),
        tag(576, "SecondarySlotFunction", &[PrintMap(SECONDARY_SLOT_FUNCTION_Z9)]),
        tag(592, "DXCropAlert", &[PrintMap(OFF_ON)]),
        tag(594, "SubjectDetection", &[PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(596, "DynamicAFAreaSize", &[
            Condition(|cx| cx.get("AFAreaMode") == 2),
            RawConv(|v, cx| cx.keep("DynamicAFAreaSize", v)),
            PrintMap(DYNAMIC_AF_AREA_MODES_Z9),
        ]),
        tag(636, "HighFrequencyFlickerReduction", &[Unknown, PrintMap(OFF_ON)]),
        tag(646, "MovieImageArea", &[Unknown, Mask(0x1), PrintMap(IMAGE_AREA_Z9B)]),
        tag(656, "MovieType", &[Unknown, PrintMap(MOVIE_TYPE_Z9)]),
        tag(658, "MovieISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(660, "MovieISOAutoControlManualMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(662, "MovieISOAutoManualMode", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(736, "MovieActiveD-Lighting", &[Unknown, PrintMap(ACTIVE_D_LIGHTING_Z7)]),
        tag(738, "MovieHighISONoiseReduction", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(744, "MovieFlickerReduction", &[PrintMap(MOVIE_FLICKER_REDUCTION_Z9)]),
        tag(746, "MovieMeteringMode", &[Unknown, PrintMap(METERING_MODE_Z7)]),
        tag(748, "MovieFocusMode", &[Unknown, PrintMap(FOCUS_MODE_Z7)]),
        tag(750, "MovieAFAreaMode", &[PrintMap(AF_AREA_MODE_Z9)]),
        tag(752, "MovieVRMode", &[Unknown, PrintMap(VR_MODE_Z9)]),
        tag(756, "MovieElectronicVR", &[Unknown, PrintMap(OFF_ON)]),
        tag(758, "MovieSoundRecording", &[Unknown, PrintMap(&[(0, "Off"), (1, "Auto"), (2, "Manual")])]),
        tag(760, "MicrophoneSensitivity", &[Unknown]),
        tag(762, "MicrophoneAttenuator", &[Unknown, PrintMap(OFF_ON)]),
        tag(764, "MicrophoneFrequencyResponse", &[Unknown, PrintMap(&[(0, "Wide Range"), (1, "Vocal Range")])]),
        tag(766, "WindNoiseReduction", &[Unknown, PrintMap(OFF_ON)]),
        tag(788, "MovieToneMap", &[Unknown, PrintMap(MOVIE_TONE_MAP_Z9)]),
        tag(794, "MovieFrameSize", &[Unknown, PrintMap(MOVIE_FRAME_SIZE_Z9)]),
        tag(796, "MovieFrameRate", &[Unknown, PrintMap(MOVIE_FRAME_RATE_Z7)]),
        tag(802, "MicrophoneJackPower", &[Unknown, PrintMap(OFF_ON)]),
        tag(803, "MovieDXCropAlert", &[Unknown, PrintMap(OFF_ON)]),
        tag(804, "MovieSubjectDetection", &[Unknown, PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(812, "MovieHighResZoom", &[Unknown, PrintMap(OFF_ON)]),
        tag(847, "CustomSettingsZ9", &[Format("undef[608]"), SubTable(&nikon_custom::SETTINGS_Z9)]),
        tag(1474, "Language", &[Unknown, PrintMap(LANGUAGE_Z9)]),
        tag(1476, "TimeZone", &[PrintMap(TIME_ZONE_Z9)]),
        tag(1482, "MonitorBrightness", &[Unknown, PrintMap(MONITOR_BRIGHTNESS_Z9)]),
        tag(1504, "AFFineTune", &[Unknown, PrintMap(OFF_ON)]),
        tag(1600, "HDMIOutputResolution", &[PrintMap(HDMI_OUTPUT_RESOLUTION_Z9)]),
        tag(1613, "SetClockFromLocationData", &[Unknown, PrintMap(OFF_ON)]),
        tag(1620, "AirplaneMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1621, "EmptySlotRelease", &[Unknown, PrintMap(&[(0, "Disable Release"), (1, "Enable Release")])]),
        tag(1656, "EnergySavingMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1680, "RecordLocationData", &[Unknown, PrintMap(OFF_ON)]),
        tag(1684, "USBPowerDelivery", &[Unknown, PrintMap(OFF_ON)]),
        tag(1693, "SensorShield", &[Unknown, PrintMap(&[(0, "Stays Open"), (1, "Closes")])]),
        tag(1754, "FocusShiftAutoReset", &[Condition(focus_shift_number_shots_condition), Unknown, PrintMap(OFF_ON)]),
        tag(1810, "PreReleaseBurstLength", &[PrintMap(&[(0, "None"), (1, "0.3 Sec"), (2, "0.5 Sec"), (3, "1 Sec")])]),
        tag(1812, "PostReleaseBurstLength", &[PrintMap(&[(0, "1 Sec"), (1, "2 Sec"), (2, "3 Sec"), (3, "Max")])]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ9v3")
};

/// Firmware version 4.x/5.x menu settings.
pub static VERTICAL_ISO_BUTTON: Names = &[
    (0, "None"),
    (1, "Preview"),
    (3, "FV Lock"),
    (4, "AE/AF Lock"),
    (5, "AE Lock Only"),
    (6, "AE Lock (reset on release)"),
    (7, "AE Lock (hold)"),
    (8, "AF Lock Only"),
    (9, "AF-On"),
    (10, "Flash Disable/Enable"),
    (11, "Bracketing Burst"),
    (12, "+NEF(RAW)"),
    (18, "Virtual Horizon"),
    (19, "Synchronized Release"),
    (20, "My Menu"),
    (21, "My Menu Top Item"),
    (22, "Playback"),
    (23, "Rating"),
    (24, "Protect"),
    (25, "Zoom"),
    (26, "Focus Peaking"),
    (27, "Flash Mode/Compensation"),
    (28, "Image Area"),
    (30, "Non-CPU Lens"),
    (31, "Active-D Lighting"),
    (32, "Exposure Delay Mode"),
    (33, "1 Stop Speed/Aperture"),
    (34, "White Balance"),
    (35, "Metering"),
    (36, "Auto Bracketing"),
    (37, "Multiple Exposure"),
    (38, "HDR Overlay"),
    (39, "Picture Control"),
    (40, "Quality"),
    (41, "Focus Mode/AF AreaMode"),
    (42, "Select Center Focus Point"),
    (44, "Record Movie"),
    (45, "Thumbnail On/Off"),
    (46, "View Histograms"),
    (47, "Choose Folder"),
    (48, "Power Aperture (Open)"),
    (49, "Power Aperture (Close)"),
    (52, "Microphone Sensitivity"),
    (53, "Release Mode"),
    (57, "Preset Focus Point"),
    (58, "AE/AWB Lock (hold)"),
    (59, "AF-AreaMode"),
    (60, "AF-AreaMode + AF-On"),
    (61, "Recall Shooting Functions"),
    (64, "Filtered Playback"),
    (65, "Same as AF-On"),
    (66, "Voice Memo"),
    (70, "Photo Shooting Bank"),
    (71, "ISO"),
    (72, "Shooting Mode"),
    (73, "Exposure Compensation"),
    (76, "Silent Mode"),
    (78, "LiveView Information"),
    (79, "AWB Lock (hold)"),
    (80, "Grid Display"),
    (81, "Starlight View"),
    (82, "Select To Send (PC)"),
    (83, "Select To Send (FTP)"),
    (84, "Pattern Tone Range"),
    (85, "Control Lock"),
    (86, "Save Focus Position"),
    (87, "Recall Focus Position"),
    (88, "Recall Shooting Functions (Hold)"),
    (89, "Set Picture Control (HLG)"),
    (90, "Skin Softening"),
    (91, "Portrait Impression Balance"),
    (92, "Fast AF-On"),
    (97, "High Frequency Flicker Reduction"),
    (98, "Switch FX/DX"),
    (99, "View Mode (Photo LV)"),
    (100, "Photo Flicker Reduction"),
    (101, "Filtered Playback (Select Criteria)"),
    (103, "Start Series Playback"),
    (104, "View Assist"),
    (105, "Hi-Res Zoom+"),
    (106, "Hi-Res Zoom-"),
    (108, "Override Other Cameras"),
    (109, "DISP - Cycle Information Display (shooting)"),
    (110, "DISP - Cycle Information Display (playback)"),
    (111, "Resume Shooting"),
    (112, "Switch Eyes"),
    (113, "Power Zoom +"),
    (114, "Power Zoom -"),
    (115, "Delete"),
    (116, "Save and Load Power Zoom Position"),
    (117, "Cycle AF-area Mode"),
    (118, "Raw Processing (Current)"),
    (119, "Raw Processing (Multiple)"),
    (120, "Trim"),
    (121, "Resize (Current)"),
    (122, "Resize (Multiple)"),
    (123, "D-Lighting"),
    (124, "Straighten"),
    (125, "Distortion Control"),
    (126, "Perspective Control"),
    (127, "Monochrome"),
    (128, "Overlay (Add)"),
    (129, "Lighten"),
    (130, "Darken"),
    (131, "Motion Blend"),
    (133, "Focus Limiter"),
    (134, "Cycle Subject Detection Options"),
    (135, "Jump To Source Image"),
];

pub static DIALS_FRAME_ADVANCE_ZOOM_POSITION_Z9: Names = &[(0, "Hold"), (1, "Focus Point"), (2, "Face Priority")];

/// Firmware version 4.x/5.x menu settings.
pub static MENU_SETTINGS_Z9V4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(72), id(154), id(204), id(208), id(248), id(328), id(444), id(548), id(554), id(570), id(596)],
    is_sub_dir: &[id(847)],
    tags: &[
        tag(72, "HighFrameRate", &[
            Hook(|cx| {
                if cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "05.10") {
                    cx.var_size += 4;
                }
            }),
            PrintMap(HIGH_FRAME_RATE_Z9),
        ]),
        tag(154, "MultipleExposureMode", &[
            RawConv(|v, cx| cx.keep("MultipleExposureMode", v)),
            PrintMap(MULTIPLE_EXPOSURE_MODE_Z9),
        ]),
        tag(156, "MultiExposureShots", &[Condition(|cx| cx.get("MultipleExposureMode") != 0)]),
        tag(204, "Intervals", &[
            Condition(interval_duration_hours_condition),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingIntervals", v)),
        ]),
        tag(208, "ShotsPerInterval", &[
            Condition(interval_duration_hours_condition),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("IntervalShootingShotsPerInterval", v)),
        ]),
        tag(248, "FocusShiftNumberShots", &[
            Condition(focus_shift_number_shots_condition),
            RawConv(|v, cx| cx.keep("FocusShiftNumberShots", v)),
        ]),
        tag(252, "FocusShiftStepWidth", &[Condition(focus_shift_number_shots_condition)]),
        tag(256, "FocusShiftInterval", &[
            Condition(focus_shift_number_shots_condition),
            PrintConv(|v, _| if v == 1 { "1 Second".into() } else { sprintf!("%.0f Seconds", v) }),
        ]),
        tag(260, "FocusShiftExposureLock", &[
            Condition(focus_shift_number_shots_condition),
            Unknown,
            PrintMap(OFF_ON),
        ]),
        tag(290, "PhotoShootingMenuBank", &[PrintMap(BANKS_Z9)]),
        tag(292, "ExtendedMenuBanks", &[PrintMap(OFF_ON)]),
        tag(328, "PhotoShootingMenuBankImageArea", &[
            RawConv(|v, cx| cx.keep("ImageArea", v)),
            PrintMap(IMAGE_AREA_Z9),
        ]),
        tag(342, "AutoISO", &[PrintMap(OFF_ON)]),
        tag(344, "ISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(346, "ISOAutoFlashLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(354, "ISOAutoShutterTime", &[
            Format("int16s"),
            ValueConv(|v, _| v / 8),
            PrintLookup(&ISO_AUTO_SHUTTER_TIME_Z9),
        ]),
        tag(436, "MovieVignetteControl", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(438, "DiffractionCompensation", &[PrintMap(OFF_ON)]),
        tag(440, "FlickerReductionShooting", &[PrintMap(OFF_ON)]),
        tag(444, "FlashControlMode", &[
            RawConv(|v, cx| cx.keep("FlashControlMode", v)),
            PrintMap(FLASH_CONTROL_MODE_Z7),
        ]),
        tag(446, "FlashMasterCompensation", &[
            Unknown,
            Format("int8s"),
            ValueConv(|v, _| v / 6),
            ValueConvInv(|v, _| 6 * v),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(450, "FlashGNDistance", &[
            Condition(|cx| cx.get("FlashControlMode") == 2),
            Unknown,
            ValueConv(|v, _| v + 3),
            PrintMap(FLASH_GN_DISTANCE),
        ]),
        tag(454, "FlashOutput", &[
            Condition(|cx| cx.get("FlashControlMode") >= 3),
            Unknown,
            ValueConv(|v, _| pow(2, -v / 3)),
            ValueConvInv(|v, _| if v > 0 { -3 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| if v > 0.99 { "Full".into() } else { sprintf!("%.1f%%", v * 100) }),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(548, "AFAreaMode", &[RawConv(|v, cx| cx.keep("AFAreaMode", v)), PrintMap(AF_AREA_MODE_Z9)]),
        tag(550, "VRMode", &[PrintMap(VR_MODE_Z9)]),
        tag(554, "BracketSet", &[RawConv(|v, cx| cx.keep("BracketSet", v)), PrintMap(BRACKET_SET_Z9)]),
        tag(556, "BracketProgram", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_PROGRAM_Z9)]),
        tag(558, "BracketIncrement", &[Condition(|cx| cx.get("BracketSet") < 3), PrintMap(BRACKET_INCREMENT_Z9)]),
        tag(570, "HDR", &[RawConv(|v, cx| cx.keep("HDR", v)), PrintMap(MULTIPLE_EXPOSURE_MODE_Z9)]),
        tag(576, "SecondarySlotFunction", &[PrintMap(SECONDARY_SLOT_FUNCTION_Z9)]),
        tag(582, "HDRLevel", &[Condition(|cx| cx.get("HDR") != "0"), PrintMap(HDR_LEVEL_Z8)]),
        tag(586, "Slot2JpgSize", &[
            Unknown,
            PrintMap(&[(0, "Large (8256x5504)"), (1, "Medium (6192x4128)"), (2, "Small (4128x2752)")]),
        ]),
        tag(592, "DXCropAlert", &[PrintMap(OFF_ON)]),
        tag(594, "SubjectDetection", &[PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(596, "DynamicAFAreaSize", &[
            Condition(|cx| cx.get("AFAreaMode") == 2),
            RawConv(|v, cx| cx.keep("DynamicAFAreaSize", v)),
            PrintMap(DYNAMIC_AF_AREA_MODES_Z9),
        ]),
        tag(636, "HighFrequencyFlickerReduction", &[Unknown, PrintMap(OFF_ON)]),
        tag(646, "MovieImageArea", &[Unknown, Mask(0x1), PrintMap(IMAGE_AREA_Z9B)]),
        tag(656, "MovieType", &[Unknown, PrintMap(MOVIE_TYPE_Z9)]),
        tag(658, "MovieISOAutoHiLimit", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(660, "MovieISOAutoControlManualMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(662, "MovieISOAutoManualMode", &[
            Unknown,
            Format("int16u"),
            ValueConv(|v, _| (v - 104) / 8),
            ValueConvInv(|v, _| 8 * (v + 104)),
            PrintMap(ISO_AUTO_HI_LIMIT_Z7),
        ]),
        tag(736, "MovieActiveD-Lighting", &[Unknown, PrintMap(ACTIVE_D_LIGHTING_Z7)]),
        tag(738, "MovieHighISONoiseReduction", &[Unknown, PrintMap(OFF_LOW_NORMAL_HIGH_Z7)]),
        tag(744, "MovieFlickerReduction", &[PrintMap(MOVIE_FLICKER_REDUCTION_Z9)]),
        tag(746, "MovieMeteringMode", &[Unknown, PrintMap(METERING_MODE_Z7)]),
        tag(748, "MovieFocusMode", &[Unknown, PrintMap(FOCUS_MODE_Z7)]),
        tag(750, "MovieAFAreaMode", &[PrintMap(AF_AREA_MODE_Z9)]),
        tag(752, "MovieVRMode", &[Unknown, PrintMap(VR_MODE_Z9)]),
        tag(756, "MovieElectronicVR", &[Unknown, PrintMap(OFF_ON)]),
        tag(758, "MovieSoundRecording", &[Unknown, PrintMap(&[(0, "Off"), (1, "Auto"), (2, "Manual")])]),
        tag(760, "MicrophoneSensitivity", &[Unknown]),
        tag(762, "MicrophoneAttenuator", &[Unknown, PrintMap(OFF_ON)]),
        tag(764, "MicrophoneFrequencyResponse", &[Unknown, PrintMap(&[(0, "Wide Range"), (1, "Vocal Range")])]),
        tag(766, "WindNoiseReduction", &[Unknown, PrintMap(OFF_ON)]),
        tag(788, "MovieToneMap", &[Unknown, PrintMap(MOVIE_TONE_MAP_Z9)]),
        tag(794, "MovieFrameSize", &[Unknown, PrintMap(MOVIE_FRAME_SIZE_Z9)]),
        tag(796, "MovieFrameRate", &[Unknown, PrintMap(MOVIE_FRAME_RATE_Z7)]),
        tag(802, "MicrophoneJackPower", &[Unknown, PrintMap(OFF_ON)]),
        tag(803, "MovieDXCropAlert", &[Unknown, PrintMap(OFF_ON)]),
        tag(804, "MovieSubjectDetection", &[Unknown, PrintMap(SUBJECT_DETECTION_Z9)]),
        tag(812, "MovieHighResZoom", &[Unknown, PrintMap(OFF_ON)]),
        tag(847, "CustomSettingsZ9v4", &[Format("undef[632]"), SubTable(&nikon_custom::SETTINGS_Z9V4)]),
        tag(1498, "Language", &[Unknown, PrintMap(LANGUAGE_Z9)]),
        tag(1500, "TimeZone", &[PrintMap(TIME_ZONE_Z9)]),
        tag(1506, "MonitorBrightness", &[Unknown, PrintMap(MONITOR_BRIGHTNESS_Z9)]),
        tag(1528, "AFFineTune", &[Unknown, PrintMap(OFF_ON)]),
        tag(1532, "NonCPULens1FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1536, "NonCPULens2FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1540, "NonCPULens3FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1544, "NonCPULens4FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1548, "NonCPULens5FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1552, "NonCPULens6FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1556, "NonCPULens7FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1560, "NonCPULens8FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1564, "NonCPULens9FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1568, "NonCPULens10FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1572, "NonCPULens11FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1576, "NonCPULens12FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1580, "NonCPULens13FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1584, "NonCPULens14FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1588, "NonCPULens15FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1592, "NonCPULens16FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1596, "NonCPULens17FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1600, "NonCPULens18FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1604, "NonCPULens19FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1608, "NonCPULens20FocalLength", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("%.1fmm", v / 10)),
        ]),
        tag(1612, "NonCPULens1MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1616, "NonCPULens2MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1620, "NonCPULens3MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1624, "NonCPULens4MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1628, "NonCPULens5MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1632, "NonCPULens6MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1636, "NonCPULens7MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1640, "NonCPULens8MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1644, "NonCPULens9MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1648, "NonCPULens10MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1652, "NonCPULens11MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1656, "NonCPULens12MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1660, "NonCPULens13MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1664, "NonCPULens14MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1668, "NonCPULens15MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1672, "NonCPULens16MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1676, "NonCPULens17MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1680, "NonCPULens18MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1684, "NonCPULens19MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1688, "NonCPULens20MaxAperture", &[
            Unknown,
            Format("int16s"),
            PrintConv(|v, _| sprintf!("f/%.1f", v / 100)),
        ]),
        tag(1704, "HDMIOutputResolution", &[PrintMap(HDMI_OUTPUT_RESOLUTION_Z9)]),
        tag(1717, "SetClockFromLocationData", &[Unknown, PrintMap(OFF_ON)]),
        tag(1724, "AirplaneMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1725, "EmptySlotRelease", &[Unknown, PrintMap(&[(0, "Disable Release"), (1, "Enable Release")])]),
        tag(1760, "EnergySavingMode", &[Unknown, PrintMap(OFF_ON)]),
        tag(1784, "RecordLocationData", &[Unknown, PrintMap(OFF_ON)]),
        tag(1788, "USBPowerDelivery", &[Unknown, PrintMap(OFF_ON)]),
        tag(1797, "SensorShield", &[Unknown, PrintMap(&[(0, "Stays Open"), (1, "Closes")])]),
        tag(1862, "AutoCapturePreset", &[PrintMap(&[(0, "1"), (1, "2"), (2, "3"), (3, "4"), (4, "5")])]),
        tag(1864, "FocusShiftAutoReset", &[Condition(focus_shift_number_shots_condition), Unknown, PrintMap(OFF_ON)]),
        tag(1922, "PreReleaseBurstLength", &[PrintMap(&[(0, "None"), (1, "0.3 Sec"), (2, "0.5 Sec"), (3, "1 Sec")])]),
        tag(1924, "PostReleaseBurstLength", &[PrintMap(&[(0, "1 Sec"), (1, "2 Sec"), (2, "3 Sec"), (3, "Max")])]),
        tag(1938, "VerticalISOButton", &[PrintMap(&[
            (0, "None"),
            (1, "Preview"),
            (3, "FV Lock"),
            (4, "AE/AF Lock"),
            (5, "AE Lock Only"),
            (6, "AE Lock (reset on release)"),
            (7, "AE Lock (hold)"),
            (8, "AF Lock Only"),
            (9, "AF-On"),
            (10, "Flash Disable/Enable"),
            (11, "Bracketing Burst"),
            (12, "+NEF(RAW)"),
            (18, "Virtual Horizon"),
            (19, "Synchronized Release"),
            (20, "My Menu"),
            (21, "My Menu Top Item"),
            (22, "Playback"),
            (23, "Rating"),
            (24, "Protect"),
            (25, "Zoom"),
            (26, "Focus Peaking"),
            (27, "Flash Mode/Compensation"),
            (28, "Image Area"),
            (30, "Non-CPU Lens"),
            (31, "Active-D Lighting"),
            (32, "Exposure Delay Mode"),
            (33, "1 Stop Speed/Aperture"),
            (34, "White Balance"),
            (35, "Metering"),
            (36, "Auto Bracketing"),
            (37, "Multiple Exposure"),
            (38, "HDR Overlay"),
            (39, "Picture Control"),
            (40, "Quality"),
            (41, "Focus Mode/AF AreaMode"),
            (42, "Select Center Focus Point"),
            (44, "Record Movie"),
            (45, "Thumbnail On/Off"),
            (46, "View Histograms"),
            (47, "Choose Folder"),
            (48, "Power Aperture (Open)"),
            (49, "Power Aperture (Close)"),
            (52, "Microphone Sensitivity"),
            (53, "Release Mode"),
            (57, "Preset Focus Point"),
            (58, "AE/AWB Lock (hold)"),
            (59, "AF-AreaMode"),
            (60, "AF-AreaMode + AF-On"),
            (61, "Recall Shooting Functions"),
            (64, "Filtered Playback"),
            (65, "Same as AF-On"),
            (66, "Voice Memo"),
            (70, "Photo Shooting Bank"),
            (71, "ISO"),
            (72, "Shooting Mode"),
            (73, "Exposure Compensation"),
            (76, "Silent Mode"),
            (78, "LiveView Information"),
            (79, "AWB Lock (hold)"),
            (80, "Grid Display"),
            (81, "Starlight View"),
            (82, "Select To Send (PC)"),
            (83, "Select To Send (FTP)"),
            (84, "Pattern Tone Range"),
            (85, "Control Lock"),
            (86, "Save Focus Position"),
            (87, "Recall Focus Position"),
            (88, "Recall Shooting Functions (Hold)"),
            (89, "Set Picture Control (HLG)"),
            (90, "Skin Softening"),
            (91, "Portrait Impression Balance"),
            (92, "Fast AF-On"),
            (97, "High Frequency Flicker Reduction"),
            (98, "Switch FX/DX"),
            (99, "View Mode (Photo LV)"),
            (100, "Photo Flicker Reduction"),
            (101, "Filtered Playback (Select Criteria)"),
            (103, "Start Series Playback"),
            (104, "View Assist"),
            (105, "Hi-Res Zoom+"),
            (106, "Hi-Res Zoom-"),
            (108, "Override Other Cameras"),
            (109, "DISP - Cycle Information Display (shooting)"),
            (110, "DISP - Cycle Information Display (playback)"),
            (111, "Resume Shooting"),
            (112, "Switch Eyes"),
            (113, "Power Zoom +"),
            (114, "Power Zoom -"),
            (115, "Delete"),
            (116, "Save and Load Power Zoom Position"),
            (117, "Cycle AF-area Mode"),
            (118, "Raw Processing (Current)"),
            (119, "Raw Processing (Multiple)"),
            (120, "Trim"),
            (121, "Resize (Current)"),
            (122, "Resize (Multiple)"),
            (123, "D-Lighting"),
            (124, "Straighten"),
            (125, "Distortion Control"),
            (126, "Perspective Control"),
            (127, "Monochrome"),
            (128, "Overlay (Add)"),
            (129, "Lighten"),
            (130, "Darken"),
            (131, "Motion Blend"),
            (133, "Focus Limiter"),
            (134, "Cycle Subject Detection Options"),
            (135, "Jump To Source Image"),
        ])]),
        tag(1940, "ExposureCompensationButton", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(1942, "ISOButton", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2002, "ViewModeShowEffectsOfSettings", &[
            Unknown,
            PrintMap(&[(0, "Always"), (1, "Only When Flash Not Used")]),
        ]),
        tag(2004, "DispButton", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2048, "ExposureDelay", &[
            Format("fixed32u"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f sec", v / 1000) } else { "Off".into() }),
        ]),
        tag(2052, "CommandDialFrameAdvanceZoom", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "05.00")),
            Unknown,
            PrintMap(DIALS_FRAME_ADVANCE_ZOOM_POSITION_Z9),
        ]),
        tag(2054, "SubCommandDialFrameAdvanceZoom", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "05.00")),
            Unknown,
            PrintMap(DIALS_FRAME_ADVANCE_ZOOM_POSITION_Z9),
        ]),
        tag(2056, "PlaybackButton", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2058, "WBButton", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2060, "BracketButton", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2062, "FlashModeButton", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2064, "LensFunc1ButtonPlaybackMode", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2066, "LensFunc2ButtonPlaybackMode", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2068, "PlaybackButtonPlaybackMode", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2070, "BracketButtonPlaybackMode", &[PrintMap(VERTICAL_ISO_BUTTON)]),
        tag(2072, "FlashModeButtonPlaybackMode", &[PrintMap(VERTICAL_ISO_BUTTON)]),
    ],
    ..TableDef::binary_rw("Nikon::MenuSettingsZ9v4")
};

pub static MORE_SETTINGS_D850: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(36, "PhotoShootingMenuBank", &[
            Condition(|cx| cx.get("FILE_TYPE") == "JPEG"),
            Mask(0x3),
            PrintMap(&[(0, "A"), (1, "B"), (2, "C"), (3, "D")]),
        ]),
        tag(37, "PrimarySlot", &[Mask(0x80), PrintMap(&[(0, "XQD Card"), (1, "SD Card")])]),
    ],
    ..TableDef::binary_rw("Nikon::MoreSettingsD850")
};

/// Multi exposure / image overlay information.
pub static MULTI_EXPOSURE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "MultiExposureVersion", &[Format("string[4]"), NotWritable]),
        tag(1, "MultiExposureMode", &[PrintMap(&[
            (0, "Off"),
            (1, "Multiple Exposure"),
            (2, "Image Overlay"),
            (3, "HDR"),
        ])]),
        tag(2, "MultiExposureShots", &[]),
        tag(3, "MultiExposureAutoGain", &[PrintMap(OFF_ON)]),
    ],
    ..TableDef::binary_rw("Nikon::MultiExposure")
};

/// Multi exposure2 / image overlay information.
pub static MULTI_EXPOSURE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "MultiExposureVersion", &[Format("string[4]"), NotWritable]),
        tag(1, "MultiExposureMode", &[PrintMap(&[(0, "Off"), (1, "Multiple Exposure"), (3, "HDR")])]),
        tag(2, "MultiExposureShots", &[]),
        tag(3, "MultiExposureOverlayMode", &[PrintMap(&[(0, "Add"), (1, "Average"), (2, "Light"), (3, "Dark")])]),
    ],
    ..TableDef::binary_rw("Nikon::MultiExposure2")
};

/// Nikon NCDB tags from MOV videos.
pub static NCDB: TableDef = TableDef {
    groups: ["MakerNotes", "Nikon", "Video"],
    tags: &[],
    ..TableDef::new("Nikon::NCDB")
};

/// Nikon NCDT atoms.
pub static NCDT: TableDef = TableDef {
    groups: ["MakerNotes", "Nikon", "Video"],
    tags: &[
        key("NCDB", "NikonNCDB", &[SubTable(&NCDB)]),
        key("NCHD", "MakerNoteVersion", &[
            Format("undef"),
            ValueConv(|v, _| {
                let v = re!(r"\x00$").replace(v, "");
                let v = re!(r"([\x00-\x1f])").replace_all(&v, |c: &Groups| cat![".", c[1].ord()]);
                re!(r"\.").replace(&v, " ")
            }),
        ]),
        key("NCM1", "PreviewImage1", &[
            Group2("Preview"),
            Binary,
            Format("undef"),
            RawConv(|v, _| when(v.len() != 0, v)),
        ]),
        key("NCM2", "PreviewImage2", &[
            Group2("Preview"),
            Binary,
            Format("undef"),
            RawConv(|v, _| when(v.len() != 0, v)),
        ]),
        key("NCTG", "NikonTags", &[SubTable(&NCTG)]),
        key("NCTH", "ThumbnailImage", &[Group2("Preview"), Binary, Format("undef")]),
        key("NCVW", "PreviewImage", &[Group2("Preview"), Binary, Format("undef")]),
    ],
    ..TableDef::new("Nikon::NCDT")
};

/// Nikon NCTG tags from MOV videos.
pub static NCTG: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_mov),
    tags: &[
        tag(0x0001, "Make", &[]),
        tag(0x0002, "Model", &[]),
        tag(0x0003, "Software", &[]),
        tag(0x0011, "CreateDate", &[Group2("Time"), PrintConv(print_date)]),
        tag(0x0012, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            PrintConv(print_date),
        ]),
        tag(0x0013, "FrameCount", &[ValueConv(|v, _| re!(" 0$").replace(v, ""))]),
        tag(0x0016, "FrameRate", &[Group2("Video"), PrintConv(|v, _| int(v * 1000 + 0.5) / 1000)]),
        tag(0x0019, "TimeZone", &[Group2("Time")]),
        tag(0x0022, "FrameWidth", &[Group2("Video")]),
        tag(0x0023, "FrameHeight", &[Group2("Video")]),
        tag(0x0032, "AudioChannels", &[Group2("Audio")]),
        tag(0x0033, "AudioBitsPerSample", &[Group2("Audio")]),
        tag(0x0034, "AudioSampleRate", &[Group2("Audio")]),
        tag(0x1001, "Rating", &[]),
        tag(0x1002, "NikonDateTime", &[Group2("Time"), PrintConv(print_date)]),
        tag(0x1013, "ElectronicVR", &[PrintMap(OFF_ON)]),
        tag(0x110829a, "ExposureTime", &[PrintConv(|v, _| print_exposure_time(v))]),
        tag(0x110829d, "FNumber", &[PrintConv(|v, _| print_f_number(v))]),
        tag(0x1108822, "ExposureProgram", &[PrintMap(&[
            (0, "Not Defined"),
            (1, "Manual"),
            (2, "Program AE"),
            (3, "Aperture-priority AE"),
            (4, "Shutter speed priority AE"),
            (5, "Creative (Slow speed)"),
            (6, "Action (High speed)"),
            (7, "Portrait"),
            (8, "Landscape"),
        ])]),
        tag(0x1109204, "ExposureCompensation", &[PrintConv(|v, _| print_fraction(v))]),
        tag(0x1109207, "MeteringMode", &[PrintMap(&[
            (0, "Unknown"),
            (1, "Average"),
            (2, "Center-weighted average"),
            (3, "Spot"),
            (4, "Multi-spot"),
            (5, "Multi-segment"),
            (6, "Partial"),
            (255, "Other"),
        ])]),
        tag(0x110920a, "FocalLength", &[PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        tag(0x110a431, "SerialNumber", &[]),
        tag(0x110a432, "LensInfo", &[PrintConv(|v, _| print_lens_info(v))]),
        tag(0x110a433, "LensMake", &[]),
        tag(0x110a434, "LensModel", &[]),
        tag(0x110a435, "LensSerialNumber", &[]),
        tag(0x1200000, "GPSVersionID", &[Group1("GPS"), Group2("Location"), PrintConv(|v, _| v.tr(" ", ".", ""))]),
        tag(0x1200001, "GPSLatitudeRef", &[
            Group1("GPS"),
            Group2("Location"),
            PrintText(&[("N", "North"), ("S", "South")]),
        ]),
        tag(0x1200002, "GPSLatitude", &[
            Group1("GPS"),
            Group2("Location"),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(0x1200003, "GPSLongitudeRef", &[
            Group1("GPS"),
            Group2("Location"),
            PrintText(&[("E", "East"), ("W", "West")]),
        ]),
        tag(0x1200004, "GPSLongitude", &[
            Group1("GPS"),
            Group2("Location"),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(0x1200005, "GPSAltitudeRef", &[
            Group1("GPS"),
            Group2("Location"),
            PrintMap(&[(0, "Above Sea Level"), (1, "Below Sea Level")]),
        ]),
        tag(0x1200006, "GPSAltitude", &[
            Group1("GPS"),
            Group2("Location"),
            PrintConv(|v, _| if re!("^(inf|undef)$").is_match(v) { v.clone() } else { cat![v, " m"] }),
        ]),
        tag(0x1200007, "GPSTimeStamp", &[
            Group1("GPS"),
            Group2("Time"),
            ValueConv(|v, _| convert_time_stamp(v).into()),
            PrintConv(|v, _| print_time_stamp(&v.to_str()).into()),
        ]),
        tag(0x1200008, "GPSSatellites", &[Group1("GPS"), Group2("Location")]),
        tag(0x1200010, "GPSImgDirectionRef", &[
            Group1("GPS"),
            Group2("Location"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        tag(0x1200011, "GPSImgDirection", &[Group1("GPS"), Group2("Location")]),
        tag(0x1200012, "GPSMapDatum", &[Group1("GPS"), Group2("Location")]),
        tag(0x120001d, "GPSDateStamp", &[
            Group1("GPS"),
            Group2("Time"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
        ]),
        tag(0x2000001, "MakerNoteVersion", &[PrintConv(|v, _| {
            let t = re!(r"^(\d{2})").replace(v, "$1.");
            re!("^0").replace(&t, "")
        })]),
        tag(0x2000005, "WhiteBalance", &[]),
        tag(0x2000007, "FocusMode", &[Writable("string")]),
        tag(0x200000b, "WhiteBalanceFineTune", &[]),
        tag(0x200001b, "CropHiSpeed", &[Count(7), Writable("int16u"), PrintLookup(&CROP_HI_SPEED)]),
        tag(0x200001e, "ColorSpace", &[PrintMap(&[(1, "sRGB"), (2, "Adobe RGB")])]),
        tag(0x200001f, "VRInfo", &[SubTable(&VR_INFO)]),
        tag(0x2000022, "ActiveD-Lighting", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Low"),
                (3, "Normal"),
                (5, "High"),
                (7, "Extra High"),
                (8, "Extra High 1"),
                (9, "Extra High 2"),
                (10, "Extra High 3"),
                (11, "Extra High 4"),
                (65535, "Auto"),
            ]),
        ]),
        choice(id(0x2000023), &[
            info("PictureControlData", &[
                StartsWith(b"01"),
                Binary,
                NotPermanent,
                Protected(1),
                Writable("undef"),
                SubTable(&PICTURE_CONTROL),
            ]),
            info("PictureControlData", &[
                StartsWith(b"02"),
                Binary,
                NotPermanent,
                Protected(1),
                Writable("undef"),
                SubTable(&PICTURE_CONTROL2),
            ]),
            info("PictureControlData", &[
                StartsWith(b"03"),
                Binary,
                NotPermanent,
                Protected(1),
                Writable("undef"),
                SubTable(&PICTURE_CONTROL3),
            ]),
            info("PictureControlData", &[
                Binary,
                NotPermanent,
                Protected(1),
                Writable("undef"),
                SubTable(&PICTURE_CONTROL_UNKNOWN),
            ]),
        ]),
        tag(0x2000024, "WorldTime", &[SubTable(&WORLD_TIME)]),
        tag(0x2000025, "ISOInfo", &[SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&ISO_INFO) })]),
        tag(0x200002a, "VignetteControl", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (3, "Normal"), (5, "High")]),
        ]),
        tag(0x200002c, "UnknownInfo", &[SubTable(&UNKNOWN_INFO)]),
        tag(0x2000032, "UnknownInfo2", &[SubTable(&UNKNOWN_INFO2)]),
        tag(0x2000039, "LocationInfo", &[SubTable(&LOCATION_INFO)]),
        tag(0x200003f, "WhiteBalanceFineTune", &[]),
        tag(0x200004e, "NikonSettings", &[SubTable(&nikon_settings::MAIN)]),
        tag(0x2000083, "LensType", &[PrintConv(|v, _| lens_type(v, &[
            (0, "MF"),
            (1, "D"),
            (2, "G"),
            (3, "VR"),
            (4, "1"),
            (6, "E"),
        ]))]),
        tag(0x2000084, "Lens", &[PrintConv(|v, _| print_lens_info(v))]),
        tag(0x2000087, "FlashMode", &[
            Writable("int8u"),
            PrintMap(&[
                (0, "Did Not Fire"),
                (1, "Fired, Manual"),
                (3, "Not Ready"),
                (7, "Fired, External"),
                (8, "Fired, Commander Mode"),
                (9, "Fired, TTL Mode"),
                (18, "LED Light"),
            ]),
        ]),
        choice(id(0x2000098), &[
            info("LensData0100", &[StartsWith(b"0100"), SubTable(&LENS_DATA00)]),
            info("LensData0101", &[StartsWith(b"0101"), SubTable(&LENS_DATA01)]),
            info("LensData0201", &[
                DataCondition(|cx| re!("^020[1-3]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA01)
                }),
            ]),
            info("LensData0204", &[
                StartsWith(b"0204"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0204)
                }),
            ]),
            info("LensData0400", &[
                DataCondition(|cx| re!("^040[01]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0400)
                }),
            ]),
            info("LensData0402", &[
                StartsWith(b"0402"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0402)
                }),
            ]),
            info("LensData0403", &[
                StartsWith(b"0403"),
                SubDirectory(&SubDir {
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0403)
                }),
            ]),
            info("LensData0800", &[
                DataCondition(|cx| re!("^080[012]").is_match(cx.data)),
                SubDirectory(&SubDir {
                    byte_order: "LittleEndian",
                    process: Some(process_nikon_encrypted),
                    write: Some(write_nikon_encrypted),
                    decrypt_start: Some(4),
                    ..SubDir::of(&LENS_DATA0800)
                }),
            ]),
            info("LensDataUnknown", &[SubDirectory(&SubDir {
                process: Some(process_nikon_encrypted),
                write: Some(write_nikon_encrypted),
                decrypt_start: Some(4),
                ..SubDir::of(&LENS_DATA_UNKNOWN)
            })]),
        ]),
        tag(
            0x20000a7,
            "ShutterCount",
            &[PrintConv(|v, _| if v == 4294965247 { "n/a".into() } else { v.clone() })],
        ),
        choice(id(0x20000a8), &[
            info("FlashInfo0100", &[
                DataCondition(|cx| re!("^010[01]").is_match(cx.data)),
                SubTable(&FLASH_INFO0100),
            ]),
            info("FlashInfo0102", &[StartsWith(b"0102"), SubTable(&FLASH_INFO0102)]),
            info("FlashInfo0103", &[
                DataCondition(|cx| re!("^010[345]").is_match(cx.data)),
                SubTable(&FLASH_INFO0103),
            ]),
            info("FlashInfo0106", &[StartsWith(b"0106"), SubTable(&FLASH_INFO0106)]),
            info("FlashInfo0107", &[
                DataCondition(|cx| re!("^010[78]").is_match(cx.data)),
                SubTable(&FLASH_INFO0107),
            ]),
            info("FlashInfoUnknown", &[SubTable(&FLASH_INFO_UNKNOWN)]),
        ]),
        tag(0x20000ab, "VariProgram", &[Writable("string")]),
        tag(0x20000b1, "HighISONoiseReduction", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Minimal"),
                (2, "Low"),
                (3, "Medium Low"),
                (4, "Normal"),
                (5, "Medium High"),
                (6, "High"),
            ]),
        ]),
        choice(id(0x20000b7), &[
            info("AFInfo2", &[StartsWith(b"0100"), SubTable(&AF_INFO2_V0100)]),
            info("AFInfo2", &[StartsWith(b"0101"), SubTable(&AF_INFO2_V0101)]),
            info("AFInfo2", &[DataCondition(|cx| re!("^020[01]").is_match(cx.data)), SubTable(&AF_INFO2_V0200)]),
            info("AFInfo2", &[DataCondition(|cx| re!("^030[01]").is_match(cx.data)), SubTable(&AF_INFO2_V0300)]),
            info("AFInfo2", &[DataCondition(|cx| re!("^040[012]").is_match(cx.data)), SubTable(&AF_INFO2_V0400)]),
        ]),
        tag(0x20000c3, "BarometerInfo", &[SubTable(&BAROMETER_INFO)]),
    ],
    ..TableDef::new("Nikon::NCTG")
};

/// Extra info found in IFD0 of NEF files.
pub static NEF_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0x0005, "DistortionInfo", &[SubTable(&DISTORTION_INFO)]),
        tag(0x0006, "VignetteInfo", &[SubTable(&VIGNETTE_INFO)]),
        tag(0x0007, "ChromaticAberrationInfo", &[SubTable(&CHROMATIC_ABERRATION_INFO)]),
        tag(0x0008, "OpticalCenterShift", &[SubTable(&OPTICAL_CENTER_SHIFT)]),
    ],
    ..TableDef::new("Nikon::NEFInfo")
};

pub static NINE_EDITS: TableDef = TableDef {
    groups: ["XML", "NineEdits", "Image"],
    process: Some(process_xmp),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("filterParametersBinary", "", &[ValueConv(|v, _| base64_data(v))]),
        key("filterParametersCustomCustomData", "", &[ValueConv(|v, _| base64_data(v))]),
        key("filterParametersExportExportData", "", &[ValueConv(|v, _| base64_data(v))]),
    ],
    ..TableDef::new("Nikon::NineEdits")
};

pub static OFFSET13_INFO_Z9: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(3050), id(3051)],
    tags: &[
        tag(3048, "AFAreaInitialXPosition", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            Format("int8s"),
            PrintConv(|v, cx| {
                let image_area = cx.get("ImageArea");
                let af_area_mode = cx.value_of("AFAreaMode");
                let fx = 0;
                let dx = 1;
                let wide_screen = 4;
                let one_to_one = 8;
                let wide_s = 3;
                let auto = 6;
                let mut start = Value::from(502);
                let mut increment = Value::from(259);
                if image_area == one_to_one {
                    start = &start + 5 * &increment;
                }
                if v < 49 && (image_area == fx || image_area == wide_screen) {
                    start = &start - &increment;
                }
                if image_area == one_to_one && af_area_mode == auto {
                    start = &start - &increment;
                }
                if image_area == dx {
                    start = 636.into();
                    increment = 388.into();
                    if af_area_mode == wide_s {
                        start = 591.into();
                        increment = 393.into();
                    }
                    if af_area_mode == auto {
                        start = &start - &increment;
                    }
                }
                let mut divisor = Value::from(3.99);
                if v >= 50 {
                    divisor = 4.01.into();
                }
                if image_area == dx || image_area == one_to_one {
                    divisor = 6.into();
                }
                let rounded_val_over_divisor = sprintf!("%.0f", v / divisor);
                let mut focus_box_width = cx.get("AFAreaInitialWidth");
                if image_area == dx || image_area == one_to_one {
                    focus_box_width = int(&focus_box_width * 2 / 3);
                }
                let skip_positions = int(focus_box_width / 2);
                start + increment * (rounded_val_over_divisor + skip_positions - 1)
            }),
        ]),
        tag(3049, "AFAreaInitialYPosition", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            Format("int8s"),
            PrintConv(|v, cx| {
                let image_area = cx.get("ImageArea");
                let af_area_mode = cx.value_of("AFAreaMode");
                let dx = 1;
                let wide_screen = 4;
                let wide_s = 3;
                let mut start = Value::from(424);
                let mut increment = Value::from(291);
                if image_area == wide_screen && v > 0 {
                    start = &start + &increment;
                }
                if image_area == dx {
                    start = 572.into();
                    increment = 436.into();
                    if af_area_mode == wide_s {
                        start = 542.into();
                        increment = 442.into();
                    }
                }
                let mut divisor = Value::from(6.67);
                if image_area == dx {
                    divisor = 10.01.into();
                }
                if image_area == wide_screen {
                    divisor = 8.01.into();
                }
                let rounded_val_over_divisor = sprintf!("%.0f", v / divisor);
                let mut focus_box_height = cx.get("AFAreaInitialHeight");
                if image_area == dx {
                    focus_box_height = int(&focus_box_height * 2 / 3);
                }
                let skip_positions = int(focus_box_height / 2);
                start + increment * (rounded_val_over_divisor + skip_positions - 1)
            }),
        ]),
        tag(3050, "AFAreaInitialWidth", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            RawConv(|v, cx| cx.keep("AFAreaInitialWidth", 1 + int(v / 4))),
        ]),
        tag(3051, "AFAreaInitialHeight", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            RawConv(|v, cx| cx.keep("AFAreaInitialHeight", 1 + int(v / 7))),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::Offset13InfoZ9")
};

pub static OPTICAL_CENTER_SHIFT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "OpticalCenterShiftVersion", &[Format("string[4]")]),
        tag(4, "OpticalCenterShiftX", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.3f", v))]),
        tag(12, "OpticalCenterShiftY", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.3f", v))]),
    ],
    ..TableDef::binary_rw("Nikon::OpticalCenterShift")
};

pub static ORIENTATION_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "RollAngle", &[
            Format("fixed32u"),
            ValueConv(|v, _| if v <= 180 { v.clone() } else { v - 360 }),
            ValueConvInv(|v, _| if v >= 0 { v.clone() } else { v + 360 }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "PitchAngle", &[
            Format("fixed32u"),
            ValueConv(|v, _| if v <= 180 { v.clone() } else { v - 360 }),
            ValueConvInv(|v, _| if v >= 0 { v.clone() } else { v + 360 }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(8, "YawAngle", &[
            Format("fixed32u"),
            ValueConv(|v, _| if v <= 180 { v.clone() } else { v - 360 }),
            ValueConvInv(|v, _| if v >= 0 { v.clone() } else { v + 360 }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::OrientationInfo")
};

pub static OTHER_INFO_D500: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(532, "NikonMeteringMode", &[
        Condition(|cx| re!(r"\bD500\b").is_match(cx.model())),
        Mask(0x3),
        PrintMap(&[(0, "Matrix"), (1, "Center"), (2, "Spot"), (3, "Highlight")]),
    ])],
    ..TableDef::binary_rw("Nikon::OtherInfoD500")
};

/// Picture Control information.
pub static PICTURE_CONTROL: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PictureControlVersion", &[Format("undef[4]"), NotWritable]),
        tag(4, "PictureControlName", &[
            Format("string[20]"),
            PrintConv(|v, cx| format_string(cx, v)),
            PrintConvInv(|v, _| v.uc()),
        ]),
        tag(24, "PictureControlBase", &[
            Format("string[20]"),
            PrintConv(|v, cx| format_string(cx, v)),
            PrintConvInv(|v, _| v.uc()),
        ]),
        tag(48, "PictureControlAdjust", &[PrintMap(&[
            (0, "Default Settings"),
            (1, "Quick Adjust"),
            (2, "Full Control"),
        ])]),
        tag(49, "PictureControlQuickAdjust", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "Normal", "%+d", 1)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(50, "Sharpness", &[
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "No Sharpening", "%d", 1)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(51, "Contrast", &[
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "Normal", "%+d", 1)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(52, "Brightness", &[
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "Normal", "%+d", 1)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(53, "Saturation", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "Normal", "%+d", 1)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(54, "HueAdjustment", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%+d", 1)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(55, "FilterEffect", &[
            DelNumber(255),
            PrintHex,
            PrintMap(&[
                (0x80, "Off"),
                (0x81, "Yellow"),
                (0x82, "Orange"),
                (0x83, "Red"),
                (0x84, "Green"),
                (0xff, "n/a"),
            ]),
        ]),
        tag(56, "ToningEffect", &[
            DelNumber(255),
            PrintHex,
            PrintMap(&[
                (0x80, "B&W"),
                (0x81, "Sepia"),
                (0x82, "Cyanotype"),
                (0x83, "Red"),
                (0x84, "Yellow"),
                (0x85, "Green"),
                (0x86, "Blue-green"),
                (0x87, "Blue"),
                (0x88, "Purple-blue"),
                (0x89, "Red-purple"),
                (0xff, "n/a"),
            ]),
        ]),
        tag(57, "ToningSaturation", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| if v == 0x7f { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::PictureControl")
};

/// Picture Control information V2.
pub static PICTURE_CONTROL2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PictureControlVersion", &[Format("undef[4]"), NotWritable]),
        tag(4, "PictureControlName", &[
            Format("string[20]"),
            PrintConv(|v, cx| format_string(cx, v)),
            PrintConvInv(|v, _| v.uc()),
        ]),
        tag(24, "PictureControlBase", &[
            Format("string[20]"),
            PrintConv(|v, cx| format_string(cx, v)),
            PrintConvInv(|v, _| v.uc()),
        ]),
        tag(48, "PictureControlAdjust", &[PrintMap(&[
            (0, "Default Settings"),
            (1, "Quick Adjust"),
            (2, "Full Control"),
        ])]),
        tag(49, "PictureControlQuickAdjust", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "Normal", "%+d", 1)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(51, "Sharpness", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(53, "Clarity", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|_, _| {
                // (ExifTool can't write this: it doesn't have the function)
                fail("Undefined subroutine &Image::ExifTool::Nikon::PrintPCInv2 called")
            }),
        ]),
        tag(55, "Contrast", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(57, "Brightness", &[
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "Normal", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(59, "Saturation", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(61, "Hue", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(63, "FilterEffect", &[
            DelNumber(255),
            PrintHex,
            PrintMap(&[
                (0x80, "Off"),
                (0x81, "Yellow"),
                (0x82, "Orange"),
                (0x83, "Red"),
                (0x84, "Green"),
                (0xff, "n/a"),
            ]),
        ]),
        tag(64, "ToningEffect", &[
            DelNumber(255),
            PrintHex,
            PrintMap(&[
                (0x80, "B&W"),
                (0x81, "Sepia"),
                (0x82, "Cyanotype"),
                (0x83, "Red"),
                (0x84, "Yellow"),
                (0x85, "Green"),
                (0x86, "Blue-green"),
                (0x87, "Blue"),
                (0x88, "Purple-blue"),
                (0x89, "Red-purple"),
                (0xff, "n/a"),
            ]),
        ]),
        tag(65, "ToningSaturation", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::PictureControl2")
};

/// Picture Control information V3.
pub static PICTURE_CONTROL3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PictureControlVersion", &[Format("undef[4]"), NotWritable]),
        tag(8, "PictureControlName", &[
            Format("string[20]"),
            PrintConv(|v, cx| format_string(cx, v)),
            PrintConvInv(|v, _| v.uc()),
        ]),
        tag(28, "PictureControlBase", &[
            Format("string[20]"),
            PrintConv(|v, cx| format_string(cx, v)),
            PrintConvInv(|v, _| v.uc()),
        ]),
        tag(54, "PictureControlAdjust", &[PrintMap(&[
            (0, "Default Settings"),
            (1, "Quick Adjust"),
            (2, "Full Control"),
        ])]),
        tag(55, "PictureControlQuickAdjust", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "Normal", "%+d", 1)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(57, "Sharpness", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(59, "MidRangeSharpness", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(61, "Clarity", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|_, _| {
                // (ExifTool can't write this: it doesn't have the function)
                fail("Undefined subroutine &Image::ExifTool::Nikon::PrintPCInv2 called")
            }),
        ]),
        tag(63, "Contrast", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(65, "Brightness", &[
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "Normal", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(67, "Saturation", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
        tag(69, "Hue", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 1)),
        ]),
        tag(71, "FilterEffect", &[
            DelNumber(255),
            PrintHex,
            PrintMap(&[
                (0x80, "Off"),
                (0x81, "Yellow"),
                (0x82, "Orange"),
                (0x83, "Red"),
                (0x84, "Green"),
                (0xff, "n/a"),
            ]),
        ]),
        tag(72, "ToningEffect", &[
            DelNumber(255),
            PrintHex,
            PrintMap(&[
                (0x80, "B&W"),
                (0x81, "Sepia"),
                (0x82, "Cyanotype"),
                (0x83, "Red"),
                (0x84, "Yellow"),
                (0x85, "Green"),
                (0x86, "Blue-green"),
                (0x87, "Blue"),
                (0x88, "Purple-blue"),
                (0x89, "Red-purple"),
                (0xff, "n/a"),
            ]),
        ]),
        tag(73, "ToningSaturation", &[
            DelNumber(255),
            ValueConv(|v, _| v - 0x80),
            ValueConvInv(|v, _| v + 0x80),
            PrintConv(|v, _| print_pc(v, "None", "%.2f", 4)),
            PrintConvInv(|v, _| print_pc_inv(v, 4)),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::PictureControl3")
};

/// Unknown Picture Control information.
pub static PICTURE_CONTROL_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "PictureControlVersion", &[Format("undef[4]"), NotWritable])],
    ..TableDef::binary_rw("Nikon::PictureControlUnknown")
};

pub static PORTRAIT_INFO_Z7II: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(160, "PortraitImpressionBalance", &[
        Condition(|cx| text_ge(cx.get("FirmwareVersion"), "01.30")),
        Format("int8u[2]"),
        PrintConv(|v, _| {
            if v == "0 0" || v == "255 255" {
                return "Off".into();
            }
            let v = v.words();
            let brightness = if v[1] == 128 {
                "Brightness: Neutral".into()
            } else {
                sprintf!("Brightness: %+.1f", (&v[1] - 128) / 4)
            };
            let color = if v[0] == 128 {
                "Color: Neutral".into()
            } else {
                sprintf!("%s: %.1f", if v[0] > 128 { "Yellow" } else { "Magenta" }, abs(&v[0] - 128) / 4)
            };
            cat![color, " ", brightness]
        }),
    ])],
    ..TableDef::binary_rw("Nikon::PortraitInfoZ7II")
};

/// These are standard EXIF tags, but they are duplicated here so we can set the family 0 group to 'MakerNotes' and
/// set the MINOR_ERRORS flag.
pub static PREVIEW_IFD: TableDef = TableDef {
    groups: ["MakerNotes", "PreviewIFD", "Image"],
    write: Some(write_exif),
    check: Some(check_exif),
    more: &[("VARS", Data::Map(&[("MINOR_ERRORS", Data::Int(1))]))],
    tags: &[
        tag(0x00fe, "SubfileType", &[
            DataMember("SubfileType"),
            RawConv(|v, cx| cx.keep("SubfileType", v)),
            PrintLookup(&exif::SUBFILE_TYPE),
        ]),
        tag(0x0103, "Compression", &[PrintMap(exif::COMPRESSION)]),
        tag(0x011a, "XResolution", &[]),
        tag(0x011b, "YResolution", &[]),
        tag(0x0128, "ResolutionUnit", &[PrintMap(&[(1, "None"), (2, "inches"), (3, "cm")])]),
        tag(0x0201, "PreviewImageStart", &[
            Permanent,
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(514),
            IsOffset,
        ]),
        tag(0x0202, "PreviewImageLength", &[
            Permanent,
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(513),
        ]),
        tag(0x0213, "YCbCrPositioning", &[PrintMap(&[(1, "Centered"), (2, "Co-sited")])]),
    ],
    ..TableDef::new("Nikon::PreviewIFD")
};

pub static ROC: TableDef = TableDef {
    groups: ["MakerNotes", "NikonScan", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "DigitalROC", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| int(v * 10))])],
    ..TableDef::binary_rw("Nikon::ROC")
};

/// Nikon NEF processing information.
pub static RETOUCH_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "RetouchInfoVersion", &[
            Format("undef[4]"),
            NotWritable,
            RawConv(|v, cx| cx.keep("RetouchInfoVersion", v)),
        ]),
        tag(5, "RetouchNEFProcessing", &[
            Condition(|cx| text_ge(cx.get("RetouchInfoVersion"), "0200")),
            PrintMap(&[(-1, "Off"), (1, "On")]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::RetouchInfo")
};

pub static ROTATION_INFO_D500: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(26, "Rotation", &[
            Mask(0x3),
            PrintMap(&[(0, "Horizontal"), (1, "Rotate 270 CW"), (2, "Rotate 90 CW"), (3, "Rotate 180")]),
        ]),
        tag(32, "Interval", &[
            Condition(|cx| cx.model() == "NIKON D5" && text_ge(cx.get("FirmwareVersion"), "1.40")),
            PrintConv(|v, _| if v > 0 { sprintf!("%.0f", v) } else { "".into() }),
        ]),
        tag(36, "IntervalFrame", &[
            Condition(|cx| cx.model() == "NIKON D5" && text_ge(cx.get("FirmwareVersion"), "1.40")),
            PrintConv(|v, _| if v > 0 { sprintf!("%.0f", v) } else { "".into() }),
        ]),
        tag(1330, "FlickerReductionIndicator", &[Mask(0x1), PrintMap(&[(0, "On"), (1, "Off")])]),
    ],
    ..TableDef::binary_rw("Nikon::RotationInfoD500")
};

/// NikonScan IFD entries.
pub static SCAN: TableDef = TableDef {
    groups: ["MakerNotes", "NikonScan", "Image"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    write_group: "NikonScan",
    more: &[("VARS", Data::Map(&[("MINOR_ERRORS", Data::Int(1))]))],
    tags: &[
        tag(0x0002, "FilmType", &[Writable("string")]),
        tag(0x0040, "MultiSample", &[Writable("string")]),
        tag(0x0041, "BitDepth", &[Writable("int16u")]),
        tag(0x0050, "MasterGain", &[
            Writable("rational64s"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0051, "ColorGain", &[
            Count(3),
            Writable("rational64s"),
            PrintConv(|v, _| sprintf!("%.2f %.2f %.2f", v.words())),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0060, "ScanImageEnhancer", &[Writable("int32u"), PrintMap(OFF_ON)]),
        tag(0x0100, "DigitalICE", &[Writable("string")]),
        tag(0x0110, "ROCInfo", &[SubTable(&ROC)]),
        tag(0x0120, "GEMInfo", &[SubTable(&GEM)]),
        tag(0x0200, "DigitalDEEShadowAdj", &[Writable("int32u")]),
        tag(0x0201, "DigitalDEEThreshold", &[Writable("int32u")]),
        tag(0x0202, "DigitalDEEHighlightAdj", &[Writable("int32u")]),
    ],
    ..TableDef::new("Nikon::Scan")
};

pub static SEQ_INFO_D6: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(36), id(40)],
    tags: &[
        tag(36, "IntervalShooting", &[
            Format("int16u"),
            RawConv(|v, cx| cx.keep("IntervalShooting", v)),
            PrintConv(|v, cx| {
                if v == 0 {
                    return "Off".into();
                }
                let i = sprintf!("Interval %.0f of %.0f", v, cx.get("IntervalShootingIntervals").truthy_or(0));
                let f = if cx.get("IntervalShootingShotsPerInterval").truthy_or(0) > 1 {
                    sprintf!(
                        " Frame %.0f of %.0f",
                        cx.get("IntervalFrame").truthy_or(0),
                        cx.get("IntervalShootingShotsPerInterval").truthy_or(0),
                    )
                } else {
                    "".into()
                };
                cat!["On: ", i, f]
            }),
        ]),
        tag(40, "IntervalFrame", &[
            Condition(|cx| cx.get("IntervalShooting") > 0),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("IntervalFrame", v)),
        ]),
        tag(43, "ImageArea", &[PrintMap(IMAGE_AREA_D6)]),
    ],
    ..TableDef::binary_rw("Nikon::SeqInfoD6")
};

pub static SEQ_INFO_Z6IIIV2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(32), id(42), id(44)],
    tags: &[
        tag(32, "FocusShiftShooting", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            RawConv(|v, cx| cx.keep("FocusShiftShooting", v)),
            PrintConv(|v, cx| {
                if v == 0 {
                    return "Off".into();
                }
                let mut i = sprintf!("Frame %.0f of %.0f", v, cx.get("FocusShiftNumberShots"));
                if cx.get("PixelShiftActive").truthy() && cx.get("PixelShiftActive") == "1" {
                    i = sprintf!("Frame %.0f", v);
                }
                cat!["On: ", i]
            }),
        ]),
        tag(42, "IntervalShooting", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("IntervalShooting", v)),
            PrintConv(interval_shooting_print),
        ]),
        tag(44, "IntervalFrame", &[
            Condition(interval_duration_hours_condition),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("IntervalFrame", v)),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::SeqInfoZ6iiiv2")
};

pub static SEQ_INFO_Z9: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(32), id(40), id(42)],
    tags: &[
        tag(32, "FocusShiftShooting", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            Hook(|cx| {
                if cx.model().starts_with("NIKON Z 8") && cx.get("FirmwareVersion").truthy()
                    && text_ge(cx.get("FirmwareVersion"), "03.00")
                {
                    cx.var_size += 2;
                }
            }),
            RawConv(|v, cx| cx.keep("FocusShiftShooting", v)),
            PrintConv(|v, cx| {
                if v == 0 {
                    return "Off".into();
                }
                let mut i = sprintf!("Frame %.0f of %.0f", v, cx.get("FocusShiftNumberShots"));
                if cx.get("PixelShiftActive").truthy() && cx.get("PixelShiftActive") == "1" {
                    i = sprintf!("Frame %.0f", v);
                }
                cat!["On: ", i]
            }),
        ]),
        tag(40, "IntervalShooting", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("IntervalShooting", v)),
            PrintConv(interval_shooting_print),
        ]),
        tag(42, "IntervalFrame", &[
            Condition(interval_duration_hours_condition),
            Format("int16u"),
            RawConv(|v, cx| cx.keep("IntervalFrame", v)),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::SeqInfoZ9")
};

pub static SETTINGS_INFO_D810: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(316, "SecondarySlotFunction", &[
        Mask(0x3),
        PrintMap(&[(0, "Overflow"), (2, "Backup"), (3, "NEF Primary + JPG Secondary")]),
    ])],
    ..TableDef::binary_rw("Nikon::SettingsInfoD810")
};

pub static SHOOTING_MENU_D500: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PhotoShootingMenuBank", &[Mask(0x3), PrintMap(&[(0, "A"), (1, "B"), (2, "C"), (3, "D")])]),
        tag(2, "PrimarySlot", &[
            Condition(|cx| re!(r"\bD500\b").is_match(cx.model())),
            Mask(0x80),
            PrintMap(&[(0, "XQD Card"), (1, "SD Card")]),
        ]),
        tag(4, "ISOAutoShutterTime", &[
            Mask(0x3f),
            PrintMap(&[
                (0, "1/4000 s"),
                (1, "1/3200 s"),
                (2, "1/2500 s"),
                (3, "1/2000 s"),
                (4, "1/1600 s"),
                (5, "1/1250 s"),
                (6, "1/1000 s"),
                (7, "1/800 s"),
                (8, "1/640 s"),
                (9, "1/500 s"),
                (10, "1/400 s"),
                (11, "1/320 s"),
                (12, "1/250 s"),
                (13, "1/200 s"),
                (14, "1/160 s"),
                (15, "1/125 s"),
                (16, "1/100 s"),
                (17, "1/80 s"),
                (18, "1/60 s"),
                (19, "1/50 s"),
                (20, "1/40 s"),
                (21, "1/30 s"),
                (22, "1/15 s"),
                (23, "1/8 s"),
                (24, "1/4 s"),
                (25, "1/2 s"),
                (26, "1 s"),
                (27, "2 s"),
                (28, "4 s"),
                (29, "8 s"),
                (30, "15 s"),
                (31, "30 s"),
                (32, "Auto (Slowest)"),
                (33, "Auto (Slower)"),
                (34, "Auto"),
                (35, "Auto (Faster)"),
                (36, "Auto (Fastest)"),
            ]),
        ]),
        tag(5, "ISOAutoHiLimit", &[
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0x24, "ISO 200"),
                (0x26, "ISO 250"),
                (0x27, "ISO 280"),
                (0x28, "ISO 320"),
                (0x2a, "ISO 400"),
                (0x2c, "ISO 500"),
                (0x2d, "ISO 560"),
                (0x2e, "ISO 640"),
                (0x30, "ISO 800"),
                (0x32, "ISO 1000"),
                (0x33, "ISO 1100"),
                (0x34, "ISO 1250"),
                (0x36, "ISO 1600"),
                (0x38, "ISO 2000"),
                (0x39, "ISO 2200"),
                (0x3a, "ISO 2500"),
                (0x3c, "ISO 3200"),
                (0x3e, "ISO 4000"),
                (0x3f, "ISO 4500"),
                (0x40, "ISO 5000"),
                (0x42, "ISO 6400"),
                (0x44, "ISO 8000"),
                (0x45, "ISO 9000"),
                (0x46, "ISO 10000"),
                (0x48, "ISO 12800"),
                (0x4a, "ISO 16000"),
                (0x4b, "ISO 18000"),
                (0x4c, "ISO 20000"),
                (0x4e, "ISO 25600"),
                (0x50, "ISO 32000"),
                (0x51, "ISO 36000"),
                (0x52, "ISO 40000"),
                (0x54, "ISO 51200"),
                (0x56, "ISO Hi 0.3"),
                (0x57, "ISO Hi 0.5"),
                (0x58, "ISO Hi 0.7"),
                (0x5a, "ISO Hi 1.0"),
                (0x60, "ISO Hi 2.0"),
                (0x66, "ISO Hi 3.0"),
                (0x6c, "ISO Hi 4.0"),
                (0x72, "ISO Hi 5.0"),
            ]),
        ]),
        tag(7, "FlickerReduction", &[Mask(0x20), PrintMap(&[(0, "Enable"), (1, "Disable")])]),
        key("7.1", "PhotoShootingMenuBankImageArea", &[
            Mask(0x7),
            PrintMap(&[
                (0, "FX (36x24)"),
                (1, "DX (24x16)"),
                (2, "5:4 (30x24)"),
                (3, "1.2x (30x20)"),
                (4, "1.3x (18x12)"),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::ShootingMenuD500")
};

/// Shot information (encrypted in some cameras)
pub static SHOT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "ShotInfoVersion", &[
            Format("string[4]"),
            NotWritable,
            RawConv(|v, cx| {
                cx.set("ShotInfoVersion", v);
                when(re!(r"^\d+$").is_match(v), v)
            }),
        ]),
        tag(4, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d\.\d+.$").is_match(v), v)),
        ]),
        tag(16, "DistortionControl", &[Condition(|cx| re!(r"P6000\b").is_match(cx.model())), PrintMap(OFF_ON)]),
        tag(102, "VR_0x66", &[
            Condition(|cx| cx.get("ShotInfoVersion") == "0204"),
            Unknown,
            Format("int8u"),
            PrintMap(&[(0, "Off"), (1, "On (normal)"), (2, "On (active)")]),
        ]),
        tag(106, "ShutterCount", &[
            Condition(|cx| cx.get("ShotInfoVersion") == "0204"),
            Priority(0),
            Format("int32u"),
        ]),
        tag(110, "DeletedImageCount", &[
            Condition(|cx| cx.get("ShotInfoVersion") == "0204"),
            Priority(0),
            Format("int32u"),
        ]),
        tag(117, "VibrationReduction", &[
            Condition(|cx| cx.get("ShotInfoVersion") == "0207"),
            Format("int8u"),
            PrintMap(&[(0, "Off"), (1, "On (1)"), (2, "On (2)"), (3, "On (3)")]),
        ]),
        tag(130, "VibrationReduction", &[
            Condition(|cx| cx.get("ShotInfoVersion") == "0204"),
            Format("int8u"),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(343, "ShutterCount", &[
            Condition(|cx| cx.get("ShotInfoVersion") == "0205"),
            Priority(0),
            Format("undef[2]"),
            ValueConv(|v, _| unpack1("n", v)),
            ValueConvInv(|v, _| pack!("n", v)),
        ]),
        tag(430, "VibrationReduction", &[
            Condition(|cx| cx.get("ShotInfoVersion") == "0205"),
            Format("int8u"),
            PrintHex,
            PrintMap(&[(0, "n/a"), (0xc, "Off"), (0xf, "On")]),
        ]),
        tag(589, "ShutterCount", &[
            Condition(|cx| cx.get("ShotInfoVersion") == "0211"),
            Priority(0),
            Format("int32u"),
        ]),
    ],
    ..TableDef::binary_rw("Nikon::ShotInfo")
};

/// Shot information for the D300S firmware 1.00 (encrypted) - ref.
pub static SHOT_INFO_D300S: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0324)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x0265, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0286, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x0324, "CustomSettingsD300S", &[Format("undef[24]"), SubTable(&nikon_custom::SETTINGS_D3)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD300S")
};

/// Shot information for the D300 firmware 1.00 (encrypted) - ref.
pub static SHOT_INFO_D300A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0316)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x025c, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0279, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x02d1, "AFFineTuneAdj", &[
            Format("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "0"),
                (0x3a, "+1"),
                (0x3b, "+2"),
                (0x3c, "+4"),
                (0x3d, "+8"),
                (0x3e, "+16"),
                (0xc2, "-16"),
                (0xc3, "-8"),
                (0xc4, "-4"),
                (0xc5, "-2"),
                (0xc6, "-1"),
                (0x103e, "+17"),
                (0x10c2, "-17"),
                (0x203d, "+9"),
                (0x203e, "+18"),
                (0x20c2, "-18"),
                (0x20c3, "-9"),
                (0x303e, "+19"),
                (0x30c2, "-19"),
                (0x403c, "+5"),
                (0x403d, "+10"),
                (0x403e, "+20"),
                (0x40c2, "-20"),
                (0x40c3, "-10"),
                (0x40c4, "-5"),
                (0x603d, "+11"),
                (0x60c3, "-11"),
                (0x803b, "+3"),
                (0x803c, "+6"),
                (0x803d, "+12"),
                (0x80c3, "-12"),
                (0x80c4, "-6"),
                (0x80c5, "-3"),
                (0xa03d, "+13"),
                (0xa0c3, "-13"),
                (0xc03c, "+7"),
                (0xc03d, "+14"),
                (0xc0c3, "-14"),
                (0xc0c4, "-7"),
                (0xe03d, "+15"),
                (0xe0c3, "-15"),
            ]),
        ]),
        tag(0x0316, "CustomSettingsD300", &[Format("undef[24]"), SubTable(&nikon_custom::SETTINGS_D3)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD300a")
};

/// Shot information for the D300 firmware 1.10 (encrypted) - ref.
pub static SHOT_INFO_D300B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x0322)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x0265, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0284, "ShutterCount", &[Priority(0), Format("int32u")]),
        choice(id(0x02dc), &[
            info("AFFineTuneAdj", &[
                Condition(|cx| cx.get("FirmwareVersion") == "1.10B"),
                Format("int16u"),
                PrintHex,
                PrintMap(&[
                    (0, "0"),
                    (0x83e, "+11"),
                    (0x8c2, "-11"),
                    (0x203c, "+3"),
                    (0x203d, "+6"),
                    (0x203e, "+12"),
                    (0x20c2, "-12"),
                    (0x20c3, "-6"),
                    (0x20c4, "-3"),
                    (0x383e, "+13"),
                    (0x38c2, "-13"),
                    (0x503d, "+7"),
                    (0x503e, "+14"),
                    (0x50c2, "-14"),
                    (0x50c3, "-7"),
                    (0x683e, "+15"),
                    (0x68c2, "-15"),
                    (0x803a, "+1"),
                    (0x803b, "+2"),
                    (0x803c, "+4"),
                    (0x803d, "+8"),
                    (0x803e, "+16"),
                    (0x80c2, "-16"),
                    (0x80c3, "-8"),
                    (0x80c4, "-4"),
                    (0x80c5, "-2"),
                    (0x80c6, "-1"),
                    (0x983e, "+17"),
                    (0x98c2, "-17"),
                    (0xb03d, "+9"),
                    (0xb03e, "+18"),
                    (0xb0c2, "-18"),
                    (0xb0c3, "-9"),
                    (0xc83e, "+19"),
                    (0xc8c2, "-19"),
                    (0xe03c, "+5"),
                    (0xe03d, "+10"),
                    (0xe03e, "+20"),
                    (0xe0c2, "-20"),
                    (0xe0c3, "-10"),
                    (0xe0c4, "-5"),
                ]),
            ]),
            info("AFFineTuneAdj", &[
                Format("int16u"),
                PrintHex,
                PrintMap(&[
                    (0, "0"),
                    (0x43e, "+13"),
                    (0x4c2, "-13"),
                    (0x183d, "+7"),
                    (0x183e, "+14"),
                    (0x18c2, "-14"),
                    (0x18c3, "-7"),
                    (0x2c3e, "+15"),
                    (0x2cc2, "-15"),
                    (0x403a, "+1"),
                    (0x403b, "+2"),
                    (0x403c, "+4"),
                    (0x403d, "+8"),
                    (0x403e, "+16"),
                    (0x40c2, "-16"),
                    (0x40c3, "-8"),
                    (0x40c4, "-4"),
                    (0x40c5, "-2"),
                    (0x40c6, "-1"),
                    (0x543e, "+17"),
                    (0x54c2, "-17"),
                    (0x683d, "+9"),
                    (0x683e, "+18"),
                    (0x68c2, "-18"),
                    (0x68c3, "-9"),
                    (0x7c3e, "+19"),
                    (0x7cc2, "-19"),
                    (0x903c, "+5"),
                    (0x903d, "+10"),
                    (0x903e, "+20"),
                    (0x90c2, "-20"),
                    (0x90c3, "-10"),
                    (0x90c4, "-5"),
                    (0xb83d, "+11"),
                    (0xb8c3, "-11"),
                    (0xe03b, "+3"),
                    (0xe03c, "+6"),
                    (0xe03d, "+12"),
                    (0xe0c3, "-12"),
                    (0xe0c4, "-6"),
                    (0xe0c5, "-3"),
                ]),
            ]),
        ]),
        tag(0x0322, "CustomSettingsD300", &[Format("undef[24]"), SubTable(&nikon_custom::SETTINGS_D3)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD300b")
};

/// Shot information for the D3S firmware 0.16 and 1.00 (encrypted) - ref.
pub static SHOT_INFO_D3S: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x02ce)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x0010, "ImageArea", &[PrintMap(&[
            (0, "FX (36x24)"),
            (1, "DX (24x16)"),
            (2, "5:4 (30x24)"),
            (3, "1.2x (30x20)"),
        ])]),
        tag(0x0221, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0242, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x02ce, "CustomSettingsD3S", &[Format("undef[27]"), SubTable(&nikon_custom::SETTINGS_D3)]),
        key("671.1", "JPGCompression", &[Mask(0x40), PrintMap(&[(0, "Size Priority"), (1, "Optimal Quality")])]),
    ],
    ..TableDef::new("Nikon::ShotInfoD3S")
};

/// Shot information for the D3X firmware 1.00 (encrypted) - ref.
pub static SHOT_INFO_D3X: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x030b)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x025d, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0280, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x030b, "CustomSettingsD3X", &[Format("undef[24]"), SubTable(&nikon_custom::SETTINGS_D3)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD3X")
};

/// Shot information for the D3 firmware 0.37 and 1.00 (encrypted) - ref.
pub static SHOT_INFO_D3A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0301)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0256, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0276, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x0301, "CustomSettingsD3", &[Format("undef[24]"), SubTable(&nikon_custom::SETTINGS_D3)]),
        key("723.1", "NikonImageSize", &[Mask(0x18), PrintMap(&[(0, "Large"), (1, "Medium"), (2, "Small")])]),
        key("723.2", "ImageQuality", &[
            Mask(0x7),
            PrintMap(&[
                (0, "NEF (RAW) + JPEG Fine"),
                (1, "NEF (RAW) + JPEG Norm"),
                (2, "NEF (RAW) + JPEG Basic"),
                (3, "NEF (RAW)"),
                (4, "TIF (RGB)"),
                (5, "JPEG Fine"),
                (6, "JPEG Normal"),
                (7, "JPEG Basic"),
            ]),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD3a")
};

/// Shot information for the D3 firmware 1.10, 2.00 and 2.01 (encrypted) - ref.
pub static SHOT_INFO_D3B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x030a)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x0010, "ImageArea", &[PrintMap(&[(0, "FX (36x24)"), (1, "DX (24x16)"), (2, "5:4 (30x24)")])]),
        tag(0x025d, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x027d, "ShutterCount", &[
            Condition(|cx| cx.get("FirmwareVersion").starts_with("1.01")),
            Priority(0),
            Format("int32u"),
        ]),
        tag(0x027f, "ShutterCount", &[
            Condition(|cx| cx.get("FirmwareVersion").starts_with("2.0")),
            Priority(0),
            Format("int32u"),
        ]),
        tag(0x028a, "PreFlashReturnStrength", &[]),
        tag(0x030a, "CustomSettingsD3", &[Format("undef[24]"), SubTable(&nikon_custom::SETTINGS_D3)]),
        key("732.1", "NikonImageSize", &[Mask(0x18), PrintMap(&[(0, "Large"), (1, "Medium"), (2, "Small")])]),
        key("732.2", "ImageQuality", &[
            Mask(0x7),
            PrintMap(&[
                (0, "NEF (RAW) + JPEG Fine"),
                (1, "NEF (RAW) + JPEG Norm"),
                (2, "NEF (RAW) + JPEG Basic"),
                (3, "NEF (RAW)"),
                (4, "TIF (RGB)"),
                (5, "JPEG Fine"),
                (6, "JPEG Normal"),
                (7, "JPEG Basic"),
            ]),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD3b")
};

/// Shot information for the D4 firmware 1.00g.
pub static SHOT_INFO_D4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0751)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x0751, "CustomSettingsD4", &[Format("undef[56]"), SubTable(&nikon_custom::SETTINGS_D4)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD4")
};

/// Shot information for D40 and D40X (encrypted) - ref.
pub static SHOT_INFO_D40: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x02d9)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0246, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x02d9, "CustomSettingsD40", &[Format("undef[12]"), SubTable(&nikon_custom::SETTINGS_D40)]),
        key("586.1", "VibrationReduction", &[Mask(0x8), PrintMap(&[(0, "Off"), (1, "On")])]),
    ],
    ..TableDef::new("Nikon::ShotInfoD40")
};

/// Shot information for the D4S firmware 1.01a.
pub static SHOT_INFO_D4S: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x189d), id(0x193d), id(0x350b)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x01d0, "SecondarySlotFunction", &[
            Mask(0x3),
            PrintMap(&[(0, "Overflow"), (2, "Backup"), (3, "NEF Primary + JPG Secondary")]),
        ]),
        tag(0x174c, "AEBracketingSteps", &[
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0, "AE Bracketing Disabled"),
                (0x20, "AE Bracketing Disabled"),
                (0x30, "AE Bracketing Disabled"),
                (0x40, "AE Bracketing Disabled"),
                (0x50, "AE Bracketing Disabled"),
                (0x81, "+3F0.3"),
                (0x82, "-3F0.3"),
                (0x83, "+2F0.3"),
                (0x84, "-2F0.3"),
                (0x85, "3F0.3"),
                (0x86, "5F0.3"),
                (0x87, "7F0.3"),
                (0x88, "9F0.3"),
                (0x91, "+3F0.5"),
                (0x92, "-3F0.5"),
                (0x93, "+2F0.5"),
                (0x94, "-2F0.5"),
                (0x95, "3F0.5"),
                (0x96, "5F0.5"),
                (0x97, "7F0.5"),
                (0x98, "9F0.5"),
                (0xa1, "+3F0.7"),
                (0xa2, "-3F0.7"),
                (0xa3, "+2F0.7"),
                (0xa4, "-2F0.7"),
                (0xa5, "3F0.7"),
                (0xa6, "5F0.7"),
                (0xa7, "7F0.7"),
                (0xa8, "9F0.7"),
                (0xb1, "+3F1"),
                (0xb2, "-3F1"),
                (0xb3, "+2F1"),
                (0xb4, "-2F1"),
                (0xb5, "3F1"),
                (0xb6, "5F1"),
                (0xb7, "7F1"),
                (0xb8, "9F1"),
                (0xc1, "+3F2"),
                (0xc2, "-3F2"),
                (0xc3, "+2F2"),
                (0xc4, "-2F2"),
                (0xc5, "3F2"),
                (0xc6, "5F2"),
                (0xd1, "+3F3"),
                (0xd2, "-3F3"),
                (0xd3, "+2F3"),
                (0xd4, "-2F3"),
                (0xd5, "3F3"),
                (0xd6, "5F3"),
            ]),
        ]),
        tag(0x174d, "WBBracketingSteps", &[
            Condition(|cx| cx.get("FILE_TYPE") != "TIFF"),
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0, "WB Bracketing Disabled"),
                (1, "b3F 1"),
                (2, "A3F 1"),
                (3, "b2F 1"),
                (4, "A2F 1"),
                (5, "3F 1"),
                (6, "5F 1"),
                (7, "7F 1"),
                (8, "9F 1"),
                (0x10, "0F 2"),
                (0x11, "b3F 2"),
                (0x12, "A3F 2"),
                (0x13, "b2F 2"),
                (0x14, "A2F 2"),
                (0x15, "3F 2"),
                (0x16, "5F 2"),
                (0x17, "7F 2"),
                (0x18, "9F 2"),
                (0x20, "0F 3"),
                (0x21, "b3F 3"),
                (0x22, "A3F 3"),
                (0x23, "b2F 3"),
                (0x24, "A2F 3"),
                (0x25, "3F 3"),
                (0x26, "5F 3"),
                (0x27, "7F 3"),
                (0x28, "9F 3"),
            ]),
        ]),
        tag(0x184d, "ReleaseMode", &[
            Mask(0xff),
            PrintMap(&[
                (0, "Single Frame"),
                (1, "Continuous High Speed"),
                (3, "Continuous Low Speed"),
                (4, "Timer"),
                (32, "Mirror-Up"),
                (64, "Quiet"),
            ]),
        ]),
        tag(0x189d, "CustomSettingsD4S", &[
            Condition(|cx| cx.get("FirmwareVersion").starts_with("1.00")),
            Format("undef[56]"),
            SubTable(&nikon_custom::SETTINGS_D4),
        ]),
        tag(0x18c2, "MultiSelectorLiveViewMode", &[
            Condition(|cx| !cx.get("FirmwareVersion").starts_with("1.00")),
            Group1("NikonCustom"),
            Mask(0xc0),
            PrintMap(&[(0, "Reset"), (1, "Zoom"), (3, "None")]),
        ]),
        tag(0x18ea, "ISOAutoShutterTime", &[
            Mask(0x3f),
            PrintMap(&[
                (0, "1/4000 s"),
                (1, "1/3200 s"),
                (2, "1/2500 s"),
                (3, "1/2000 s"),
                (4, "1/1600 s"),
                (5, "1/1250 s"),
                (6, "1/1000 s"),
                (7, "1/800 s"),
                (8, "1/640 s"),
                (9, "1/500 s"),
                (10, "1/400 s"),
                (11, "1/320 s"),
                (12, "1/250 s"),
                (13, "1/200 s"),
                (14, "1/160 s"),
                (15, "1/125 s"),
                (16, "1/100 s"),
                (17, "1/80 s"),
                (18, "1/60 s"),
                (19, "1/50 s"),
                (20, "1/40 s"),
                (21, "1/30 s"),
                (22, "1/15 s"),
                (23, "1/8 s"),
                (24, "1/4 s"),
                (25, "1/2 s"),
                (26, "1 s"),
                (27, "2 s"),
                (28, "4 s"),
                (29, "8 s"),
                (30, "15 s"),
                (31, "30 s"),
                (32, "Auto (Slowest)"),
                (33, "Auto (Slower)"),
                (34, "Auto"),
                (35, "Auto (Faster)"),
                (36, "Auto (Fastest)"),
            ]),
        ]),
        tag(0x18eb, "ISOAutoHiLimit", &[
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (0x24, "ISO 200"),
                (0x26, "ISO 250"),
                (0x27, "ISO 280"),
                (0x28, "ISO 320"),
                (0x2a, "ISO 400"),
                (0x2c, "ISO 500"),
                (0x2d, "ISO 560"),
                (0x2e, "ISO 640"),
                (0x30, "ISO 800"),
                (0x32, "ISO 1000"),
                (0x33, "ISO 1100"),
                (0x34, "ISO 1250"),
                (0x36, "ISO 1600"),
                (0x38, "ISO 2000"),
                (0x39, "ISO 2200"),
                (0x3a, "ISO 2500"),
                (0x3c, "ISO 3200"),
                (0x3e, "ISO 4000"),
                (0x3f, "ISO 4500"),
                (0x40, "ISO 5000"),
                (0x42, "ISO 6400"),
                (0x44, "ISO 8000"),
                (0x45, "ISO 9000"),
                (0x46, "ISO 10000"),
                (0x48, "ISO 12800"),
                (0x4a, "ISO 16000"),
                (0x4b, "ISO 18000"),
                (0x4c, "ISO 20000"),
                (0x4e, "ISO 25600"),
                (0x50, "ISO 32000"),
                (0x51, "ISO 36000"),
                (0x52, "ISO 40000"),
                (0x54, "ISO 51200"),
                (0x56, "ISO Hi 0.3"),
                (0x57, "ISO Hi 0.5"),
                (0x58, "ISO Hi 0.7"),
                (0x5a, "ISO Hi 1.0"),
                (0x60, "ISO Hi 2.0"),
                (0x66, "ISO Hi 3.0"),
                (0x6c, "ISO Hi 4.0"),
                (0x72, "ISO Hi 5.0"),
            ]),
        ]),
        tag(0x193d, "CustomSettingsD4S", &[
            Condition(|cx| !cx.get("FirmwareVersion").starts_with("1.00")),
            Format("undef[56]"),
            SubTable(&nikon_custom::SETTINGS_D4),
        ]),
        tag(0x350b, "OrientationInfo", &[Format("undef[12]"), SubTable(&ORIENTATION_INFO)]),
        tag(0x3693, "Rotation", &[
            Mask(0x30),
            PrintMap(&[(0, "Horizontal"), (1, "Rotate 270 CW"), (2, "Rotate 90 CW"), (3, "Rotate 180")]),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD4S")
};

/// Shot information for the D5 firmware 1.10a and D500 firmware 1.01 (encrypted)
pub static SHOT_INFO_D500: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x0010), id(0x0014), id(0x002c), id(0x0050), id(0x0058), id(0x00a0), id(0x00a8)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(12))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x0010, "RotationInfoOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ROTATION_INFO_D500) }),
        ]),
        tag(0x0014, "JPGInfoOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&JPG_INFO_D500) }),
        ]),
        tag(0x002c, "BracketingOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&BRACKETING_INFO_D500) }),
        ]),
        tag(0x0050, "ShootingMenuOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&SHOOTING_MENU_D500) }),
        ]),
        tag(0x0058, "CustomSettingsOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&CUSTOM_SETTINGS_D500) }),
        ]),
        tag(0x00a0, "OrientationOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
        tag(0x00a8, "OtherOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&OTHER_INFO_D500) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD500")
};

/// Shot information for the D5000 firmware 1.00 (encrypted) - ref.
pub static SHOT_INFO_D5000: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0378)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x02b5, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x02d6, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x0378, "CustomSettingsD5000", &[Format("undef[34]"), SubTable(&nikon_custom::SETTINGS_D5000)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD5000")
};

/// Shot information for the D5100 firmware 1.00f (encrypted) - ref.
pub static SHOT_INFO_D5100: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0407)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x0321, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x0407, "CustomSettingsD5100", &[Format("undef[34]"), SubTable(&nikon_custom::SETTINGS_D5100)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD5100")
};

/// Shot information for the D5200 firmware 1.00 (encrypted) - ref.
pub static SHOT_INFO_D5200: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0cd5)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x0bd8, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x0cd5, "CustomSettingsD5200", &[Format("undef[34]"), SubTable(&nikon_custom::SETTINGS_D5200)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD5200")
};

/// Shot information for the D6 firmware 1.00 (encrypted)
pub static SHOT_INFO_D6: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    is_sub_dir: &[id(0x0030), id(0x009c), id(0x00a4)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(36))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[8]"), NotWritable]),
        tag(0x0024, "NumberOffsets", &[Format("int32u"), NotWritable]),
        tag(0x0030, "SequenceOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&SEQ_INFO_D6) }),
        ]),
        tag(0x009c, "OrientationOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
        tag(0x00a4, "IntervalOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&INTERVAL_INFO_D6) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD6")
};

/// Shot information for the D610 firmware 1.00 (encrypted) - ref.
pub static SHOT_INFO_D610: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x07cf)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x07cf, "CustomSettingsD610", &[Format("undef[48]"), SubTable(&nikon_custom::SETTINGS_D610)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD610")
};

/// Shot information for the D700 firmware 1.02f (encrypted)
pub static SHOT_INFO_D700: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0324)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x0265, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0287, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x0324, "CustomSettingsD700", &[Format("undef[48]"), SubTable(&nikon_custom::SETTINGS_D700)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD700")
};

/// Shot information for the D7000 firmware 1.01d (encrypted)
pub static SHOT_INFO_D7000: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0404)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x0320, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x0404, "CustomSettingsD7000", &[Format("undef[48]"), SubTable(&nikon_custom::SETTINGS_D7000)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD7000")
};

/// Shot information for the D7500.
pub static SHOT_INFO_D7500: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x00a0)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(12))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x00a0, "OrientOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD7500")
};

/// Shot information for the D780.
pub static SHOT_INFO_D780: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x009c)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(36))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x009c, "OrientOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD780")
};

/// Shot information for D80 (encrypted) - ref.
pub static SHOT_INFO_D80: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x02ec)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x024a, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x02c4, "NikonImageSize", &[
            Mask(0xf0),
            PrintMap(&[(0, "Large (10.0 M)"), (1, "Medium (5.6 M)"), (2, "Small (2.5 M)")]),
        ]),
        tag(0x02ec, "CustomSettingsD80", &[Format("undef[17]"), SubTable(&nikon_custom::SETTINGS_D80)]),
        key("590.1", "Rotation", &[
            Mask(0x7),
            PrintMap(&[(0, "Horizontal"), (1, "Rotate 270 CW"), (2, "Rotate 90 CW"), (3, "Rotate 180")]),
        ]),
        key("590.2", "VibrationReduction", &[Mask(0x18), PrintMap(&[(0, "Off"), (3, "On")])]),
        key("590.3", "FlashFired", &[Mask(0xe0), PrintBits(&[(1, "Internal"), (2, "External")])]),
        key("708.1", "ImageQuality", &[
            Mask(0xf),
            PrintMap(&[
                (0, "NEF (RAW)"),
                (1, "JPEG Fine"),
                (2, "JPEG Normal"),
                (3, "JPEG Basic"),
                (4, "NEF (RAW) + JPEG Fine"),
                (5, "NEF (RAW) + JPEG Normal"),
                (6, "NEF (RAW) + JPEG Basic"),
            ]),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD80")
};

/// Shot information for the D800 firmware 1.01a (encrypted) - ref.
pub static SHOT_INFO_D800: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x06ec)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x04c0, "RepeatingFlashOutputExternal", &[
            ValueConv(|v, _| pow(2, -v / 6)),
            ValueConvInv(|v, _| if v > 0 { -6 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x04c2, "RepeatingFlashRateExternal", &[
            DelNumber(0),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " Hz"]),
            PrintConvInv(first_number),
        ]),
        tag(0x04c3, "RepeatingFlashCountExternal", &[DelNumber(0), RawConv(|v, _| when(v.truthy(), v))]),
        tag(0x04d2, "FlashExposureComp2", &[
            Format("int8s"),
            ValueConv(|v, _| -v / 6),
            ValueConvInv(|v, _| -6 * v),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x04da, "RepeatingFlashRateBuilt-in", &[
            DelNumber(0),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " Hz"]),
            PrintConvInv(first_number),
        ]),
        tag(0x04db, "RepeatingFlashCountBuilt-in", &[DelNumber(0), RawConv(|v, _| when(v.truthy(), v))]),
        tag(0x051c, "SequenceNumber", &[]),
        tag(0x05fb, "ShutterCount", &[Format("int32u")]),
        tag(0x06ec, "CustomSettingsD800", &[Format("undef[48]"), SubTable(&nikon_custom::SETTINGS_D800)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD800")
};

/// Shot information for the D810 firmware 1.00/1.01 (encrypted)
pub static SHOT_INFO_D810: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x0010), id(0x0024), id(0x0038), id(0x0040), id(0x0084)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(12))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x0010, "SettingsOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&SETTINGS_INFO_D810) }),
        ]),
        tag(0x0024, "BracketingOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&BRACKETING_INFO_D810) }),
        ]),
        tag(0x0038, "ISOAutoOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ISO_AUTO_INFO_D810) }),
        ]),
        tag(0x0040, "CustomSettingsOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&nikon_custom::SETTINGS_D810) }),
        ]),
        tag(0x0084, "OrientationOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD810")
};

/// Shot information for the D850 firmware 1.00b (encrypted)
pub static SHOT_INFO_D850: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x0010), id(0x004c), id(0x0058), id(0x00a0)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(12))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[5]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x0010, "MenuSettingsOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&MENU_SETTINGS_D850) }),
        ]),
        tag(0x004c, "MoreSettingsOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&MORE_SETTINGS_D850) }),
        ]),
        tag(0x0058, "CustomSettingsOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&nikon_custom::SETTINGS_D850) }),
        ]),
        tag(0x00a0, "OrientationOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoD850")
};

/// Shot information for D90 (encrypted) - ref.
pub static SHOT_INFO_D90: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(0x0374)],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[Format("string[5]"), NotWritable]),
        tag(0x02b5, "ISO2", &[
            ValueConv(|v, _| 100 * exp((v / 12 - 5) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 5) * 12),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x02d5, "ShutterCount", &[Priority(0), Format("int32u")]),
        tag(0x0374, "CustomSettingsD90", &[Format("undef[36]"), SubTable(&nikon_custom::SETTINGS_D90)]),
    ],
    ..TableDef::new("Nikon::ShotInfoD90")
};

/// Shot information for the Z6III firmware 1.00 and firmware 2.0 (encrypted)
pub static SHOT_INFO_Z6III: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x0030), id(0x0088), id(0x0090)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(36))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[8]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x000e, "FirmwareVersion2", &[Format("string[8]"), NotWritable]),
        tag(0x0018, "FirmwareVersion3", &[Format("string[8]"), NotWritable]),
        tag(0x0024, "NumberOffsets", &[Format("int32u"), NotWritable]),
        choice(id(0x0030), &[
            info("SequenceOffset", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON Z6_3\b").is_match(cx.model())
                        && cx.get("FirmwareVersion").truthy()
                        && text_lt(cx.get("FirmwareVersion"), "02.00")
                }),
                Format("int32u"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&SEQ_INFO_Z9) }),
            ]),
            info("SequenceOffset", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON Z6_3\b").is_match(cx.model())
                        && cx.get("FirmwareVersion").truthy()
                        && text_ge(cx.get("FirmwareVersion"), "02.00")
                }),
                Format("int32u"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&SEQ_INFO_Z6IIIV2) }),
            ]),
        ]),
        tag(0x0088, "OrientationOffset", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
        choice(id(0x0090), &[
            info("MenuOffset", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON Z6_3\b").is_match(cx.model())
                        && cx.get("FirmwareVersion").truthy()
                        && text_lt(cx.get("FirmwareVersion"), "02.00")
                }),
                Format("int32u"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&MENU_SETTINGS_Z6III) }),
            ]),
            info("MenuOffset", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON Z6_3\b").is_match(cx.model())
                        && cx.get("FirmwareVersion").truthy()
                        && text_ge(cx.get("FirmwareVersion"), "02.00")
                }),
                Format("int32u"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&MENU_SETTINGS_Z6II_IV2) }),
            ]),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoZ6III")
};

/// Shot information for the Z7II firmware 1.00 (encrypted)
pub static SHOT_INFO_Z7II: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x0030), id(0x0038), id(0x0088), id(0x0098), id(0x00a0)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(36))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[8]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x000e, "FirmwareVersion2", &[Format("string[8]"), NotWritable]),
        tag(0x0018, "FirmwareVersion3", &[Format("string[8]"), NotWritable]),
        tag(0x0024, "NumberOffsets", &[Format("int32u"), NotWritable]),
        tag(0x0030, "IntervalOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&INTERVAL_INFO_Z7II) }),
        ]),
        tag(0x0038, "PortraitOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&PORTRAIT_INFO_Z7II) }),
        ]),
        tag(0x0088, "OrientationOffset", &[
            Condition(|cx| re!(r"(?i)^NIKON Z f\b").is_match(cx.model())),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
        tag(0x0098, "OrientationOffset", &[
            Condition(|cx| re!(r"(?i)^NIKON Z (30|5|50|6|6_2|7|7_2|8|fc)\b").is_match(cx.model())),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
        tag(0x00a0, "MenuOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&MENU_INFO_Z7II) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoZ7II")
};

/// Shot information for the Z8 firmware 1.00 (encrypted)
pub static SHOT_INFO_Z8: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x0030), id(0x0080), id(0x0084), id(0x008c)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(36))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[8]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x000e, "FirmwareVersion2", &[Format("string[8]"), NotWritable]),
        tag(0x0018, "FirmwareVersion3", &[Format("string[8]"), NotWritable]),
        tag(0x0024, "NumberOffsets", &[Format("int32u"), NotWritable]),
        tag(0x0030, "SequenceOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&SEQ_INFO_Z9) }),
        ]),
        tag(0x0080, "AutoCaptureOffset", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "02.00")),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&AUTO_CAPTURE_INFO) }),
        ]),
        tag(0x0084, "OrientOffset", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
        tag(0x008c, "MenuOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&MENU_INFO_Z8) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoZ8")
};

/// Shot information for the Z9 firmware 1.00 (encrypted)
pub static SHOT_INFO_Z9: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_nikon_encrypted),
    write: Some(write_nikon_encrypted),
    check: Some(ExifTool::check_binary_data),
    writable: "1",
    data_members: &[id(0x0004)],
    is_sub_dir: &[id(0x0030), id(0x0058), id(0x0080), id(0x0084), id(0x008c)],
    more: &[("VARS", Data::Map(&[("NIKON_OFFSETS", Data::Int(36))]))],
    tags: &[
        tag(0x0000, "ShotInfoVersion", &[Format("string[4]"), NotWritable]),
        tag(0x0004, "FirmwareVersion", &[
            Format("string[8]"),
            NotWritable,
            DataMember("FirmwareVersion"),
            RawConv(|v, cx| cx.keep("FirmwareVersion", v)),
        ]),
        tag(0x000e, "FirmwareVersion2", &[Format("string[8]"), NotWritable]),
        tag(0x0018, "FirmwareVersion3", &[Format("string[8]"), NotWritable]),
        tag(0x0024, "NumberOffsets", &[Format("int32u"), NotWritable]),
        tag(0x0030, "SequenceOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&SEQ_INFO_Z9) }),
        ]),
        tag(0x0058, "Offset13", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "03.01")),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&OFFSET13_INFO_Z9) }),
        ]),
        tag(0x0080, "AutoCaptureOffset", &[
            Condition(|cx| cx.get("FirmwareVersion").truthy() && text_ge(cx.get("FirmwareVersion"), "04.00")),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&AUTO_CAPTURE_INFO) }),
        ]),
        tag(0x0084, "OrientOffset", &[
            Condition(|cx| cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96"),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&ORIENTATION_INFO) }),
        ]),
        tag(0x008c, "MenuOffset", &[
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&MENU_INFO_Z9) }),
        ]),
    ],
    ..TableDef::new("Nikon::ShotInfoZ9")
};

pub static TYPE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0003, "Quality", &[]),
        tag(0x0004, "ColorMode", &[]),
        tag(0x0005, "ImageAdjustment", &[]),
        tag(0x0006, "CCDSensitivity", &[]),
        tag(0x0007, "WhiteBalance", &[]),
        tag(0x0008, "Focus", &[]),
        tag(0x000a, "DigitalZoom", &[]),
        tag(0x000b, "Converter", &[]),
    ],
    ..TableDef::new("Nikon::Type2")
};

/// Unknown information.
pub static UNKNOWN_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "UnknownInfoVersion", &[
        DataCondition(|cx| re!(r"^\d{4}").is_match(cx.data)),
        Unknown,
        Format("undef[4]"),
        NotWritable,
    ])],
    ..TableDef::binary_rw("Nikon::UnknownInfo")
};

/// More unknown information.
pub static UNKNOWN_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "UnknownInfo2Version", &[
        DataCondition(|cx| re!(r"^\d{4}").is_match(cx.data)),
        Unknown,
        Format("undef[4]"),
        NotWritable,
    ])],
    ..TableDef::binary_rw("Nikon::UnknownInfo2")
};

/// Vibration Reduction information.
pub static VR_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "VRInfoVersion", &[Format("undef[4]"), NotWritable]),
        tag(4, "VibrationReduction", &[PrintMap(&[(0, "n/a"), (1, "On"), (2, "Off")])]),
        choice(id(6), &[
            info("VRMode", &[
                Condition(|cx| {
                    re!(r"(?i)^NIKON Z (30|5|50|6|6_2|7|7_2|8|f|fc|9)\b").is_match(cx.model())
                        || re!(r"(?i)^NIKON Z(5_2|50_2|6_3)\b").is_match(cx.model())
                }),
                PrintMap(&[(0, "Off"), (1, "Normal"), (3, "Sport")]),
            ]),
            info("VRMode", &[PrintMap(&[(0, "Normal"), (1, "On (1)"), (2, "Active"), (3, "Sport")])]),
        ]),
        tag(8, "VRType", &[PrintMap(&[(2, "In-body"), (3, "In-body + Lens")])]),
    ],
    ..TableDef::binary_rw("Nikon::VRInfo")
};

pub static VIGNETTE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "VignetteCorrectionVersion", &[Format("string[4]")]),
        tag(20, "VignetteCoefficient4", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.5f", v))]),
        tag(36, "VignetteCoefficient1", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.5f", v))]),
        tag(52, "VignetteCoefficient2", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.5f", v))]),
        tag(68, "VignetteCoefficient3", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.5f", v))]),
        tag(96, "VignetteAppliedStrength", &[Format("rational64s"), PrintConv(|v, _| sprintf!("%.3f", v))]),
    ],
    ..TableDef::binary_rw("Nikon::VignetteInfo")
};

/// World Time information.
pub static WORLD_TIME: TableDef = TableDef {
    groups: ["MakerNotes", "", "Time"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "TimeZone", &[
            Format("int16s"),
            PrintConv(|v, _| {
                let sign = if v < 0 { "-" } else { "+" };
                let h = int(abs(v) / 60);
                sprintf!("%s%.2d:%.2d", sign, h, abs(v) - 60 * &h)
            }),
            PrintConvInv(|v, _| {
                if re!("Z$").is_match(v) {
                    return 0.into();
                }
                if let Some(c) = re!(r"([-+])(\d{1,2}):?(\d{2})$").captures(v) {
                    return cat![c[1], &c[2] * 60 + &c[3]];
                }
                if let Some(c) = re!(r"^(\d{2})(\d{2})$").captures(v) {
                    return &c[1] * 60 + &c[2];
                }
                Undef
            }),
        ]),
        tag(2, "DaylightSavings", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(3, "DateDisplayFormat", &[PrintMap(&[(0, "Y/M/D"), (1, "M/D/Y"), (2, "D/M/Y")])]),
    ],
    ..TableDef::binary_rw("Nikon::WorldTime")
};

/// Nikon XMP tags written in NKSC metadata.
pub static AST: TableDef = TableDef {
    groups: ["XMP", "XMP-ast", "Image"],
    process: Some(process_xmp),
    namespace: Namespace::Prefix("ast"),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("GPSAltitude", "", &[
            Group2("Location"),
            ValueConv(|v, _| {
                let v = base64_data(v);
                let save_order = byte_order();
                set_byte_order("II");
                let v = get_double(&v, 0);
                set_byte_order(Str::from(save_order));
                v
            }),
            PrintConv(|v, _| cat![v, " m"]),
        ]),
        key("GPSAltitudeRef", "", &[
            Group2("Location"),
            ValueConv(|v, _| {
                let v = base64_data(v);
                unpack("C*", v.target()).join(".")
            }),
            PrintMap(&[(0, "Above Sea Level"), (1, "Below Sea Level")]),
        ]),
        key("GPSImgDirection", "", &[
            Group2("Location"),
            ValueConv(|v, _| {
                let v = base64_data(v);
                let save_order = byte_order();
                set_byte_order("II");
                let v = get_double(&v, 0);
                set_byte_order(Str::from(save_order));
                v
            }),
            PrintConv(|v, _| sprintf!("%.2f", v)),
        ]),
        key("GPSImgDirectionRef", "", &[
            Group2("Location"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        key("GPSLatitude", "", &[
            Group2("Location"),
            ValueConv(|v, _| {
                let v = base64_data(v);
                let save_order = byte_order();
                set_byte_order("II");
                let v = get_double(&v, 0) + get_double(&v, 8) / 60 + get_double(&v, 16) / 3600;
                set_byte_order(Str::from(save_order));
                v
            }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        key("GPSLatitudeRef", "", &[
            Group2("Location"),
            ValueConv(|v, _| {
                let v = base64_data(v);
                unpack1("V", v.target())
            }),
            PrintMap(&[(0, "North"), (1, "South")]),
        ]),
        key("GPSLongitude", "", &[
            Group2("Location"),
            ValueConv(|v, _| {
                let v = base64_data(v);
                let save_order = byte_order();
                set_byte_order("II");
                let v = get_double(&v, 0) + get_double(&v, 8) / 60 + get_double(&v, 16) / 3600;
                set_byte_order(Str::from(save_order));
                v
            }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        key("GPSLongitudeRef", "", &[
            Group2("Location"),
            ValueConv(|v, _| {
                let v = base64_data(v);
                unpack1("V", v.target())
            }),
            PrintMap(&[(2, "East"), (3, "West")]),
        ]),
        key("GPSMapDatum", "", &[Group2("Location")]),
        key("GPSVersionID", "", &[
            Group2("Location"),
            ValueConv(|v, _| {
                let v = base64_data(v);
                unpack("C*", v.target()).join(".")
            }),
        ]),
        key("IPTC", "", &[Binary, SubTable(&iptc::MAIN), Encoding("Base64")]),
        key("XMLPackets", "", &[Binary, SubTable(&xmp::MAIN), Encoding("Base64")]),
        key("about", "", &[]),
        key("version", "", &[]),
    ],
    ..TableDef::new("Nikon::ast")
};

pub static NINE: TableDef = TableDef {
    groups: ["XMP", "XMP-nine", "Image"],
    process: Some(process_xmp),
    namespace: Namespace::Prefix("nine"),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("Label", "", &[]),
        key("NineEdits", "", &[
            Binary,
            SubDirectory(&SubDir {
                more: &[("IgnoreProp", Data::Map(&[("userData", Data::Int(1))]))],
                ..SubDir::of(&NINE_EDITS)
            }),
        ]),
        key("Rating", "", &[]),
        key("Trim", "", &[ValueConv(|v, _| base64_data(v))]),
        key("about", "", &[]),
        key("version", "", &[]),
    ],
    ..TableDef::new("Nikon::nine")
};

pub static SDC: TableDef = TableDef {
    groups: ["XMP", "XMP-sdc", "Image"],
    process: Some(process_xmp),
    namespace: Namespace::Prefix("sdc"),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("about", "", &[]),
        key("appname", "AppName", &[]),
        key("appversion", "AppVersion", &[]),
        key("version", "", &[]),
    ],
    ..TableDef::new("Nikon::sdc")
};

fn af_points_used_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = v.tr(" ", "", "d");
    pack!("H*", v)
}

fn auto_capture_criteria_condition(cx: &mut Cx<'_>) -> bool {
    cx.get("AutoCapturedFrame").truthy() && cx.get("AutoCapturedFrame") != "0"
}

fn wb_rggb_levels_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut a = v.words();
    a[0] = &a[0] * 2;
    a[3] = &a[3] * 2;
    a.join(" ")
}

fn wb_rggb_levels_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut a = v.words();
    a[0] = &a[0] / 2;
    a[3] = &a[3] / 2;
    a.join(" ")
}

fn flash_output_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"(\d+)").captures(v) { &c[1] / 100 } else { 1.into() }
}

fn interval_shooting_print(v: &Value, cx: &mut Cx<'_>) -> Value {
    if v == 0 {
        return "Off".into();
    }
    let i = sprintf!("Interval %.0f of %.0f", v, cx.get("IntervalShootingIntervals").truthy_or(0));
    let f = if cx.get("IntervalShootingShotsPerInterval").truthy_or(0) > 1 {
        sprintf!(
            " Frame %.0f of %.0f",
            cx.get("IntervalFrame").truthy_or(0),
            cx.get("IntervalShootingShotsPerInterval").truthy_or(0),
        )
    } else {
        "".into()
    };
    cat!["On: ", i, f]
}

fn focus_distance_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut v = v.clone();
    if v == "inf" {} else {
        v = re!(r"\s*m$").replace(&v, "");
    }
    v
}

fn program_shift_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let [a, b, c] = unpack("c3", v).array();
    if c.truthy() { a * (b / c) } else { 0.into() }
}

fn interval_duration_hours_condition(cx: &mut Cx<'_>) -> bool {
    cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96" && cx.get("IntervalShooting") > 0
}

fn focus_shift_number_shots_condition(cx: &mut Cx<'_>) -> bool {
    cx.get("ShutterMode").truthy() && cx.get("ShutterMode") != "96" && cx.get("FocusShiftShooting") > 0
}

/// "On (8288x5520 cropped to 5408x3600 at pixel 1440,960)"
fn crop_hi_speed(v: &Value, inverse: bool, names: &Lookup) -> Value {
    if inverse {
        return Undef;
    }
    let a = v.words();
    if a.len() != 7 {
        return cat!["Unknown (", v, ")"];
    }
    let name = names.look_up(&a[0]).unwrap_or_else(|| cat!["Unknown (", a[0], ")"]);
    cat![name, " (", a[1], "x", a[2], " cropped to ", a[3], "x", a[4], " at pixel ", a[5], ",", a[6], ")"]
}

/// "Single-Frame, Auto ISO"
fn shooting_mode(v: &Value, cx: &mut Cx<'_>) -> Value {
    let is_single = !(v & 0x87).truthy();
    if is_single && !v.truthy() {
        return "Single-Frame".into();
    }
    let is_d70 = re!(r"D70\b").is_match(cx.model());
    let names = [
        (0, "Continuous"),
        (1, "Delay"),
        (2, "PC Control"),
        (3, "Self-timer"),
        (4, "Exposure Bracketing"),
        (5, if is_d70 { "Unused LE-NR Slowdown" } else { "Auto ISO" }),
        (6, "White-Balance Bracketing"),
        (7, "IR Control"),
        (8, "D-Lighting Bracketing"),
        (11, "Pre-capture"),
    ];
    cat![if is_single { "Single-Frame, " } else { "" }, bits(v, &names, 32)]
}

/// The numbers of the directory and of the file show whether this has the little-endian byte order. If both orders are
/// possible, it depends on the camera.
fn is_little_endian(cx: &mut Cx<'_>) -> bool {
    let is_valid = |a: Values| num_ge(&a[0], 100) && num_le(&a[0], 999) && num_le(&a[1], 9999);
    let is_little = is_valid(unpack("x6vv", cx.data));
    if is_little != is_valid(unpack("x6nn", cx.data)) {
        return is_little;
    }
    re!("^NIKON (D4S|D750|D810|D3300|D5200|D5300|D5500|D7100)$").is_match(cx.model())
}

/// This directory is removed when the file is written.
fn no_versions(_: &mut ExifTool, _: &mut DirInfo, _: Table) -> Option<Str> {
    None
}

/// The bytes for an exposure: the number of steps with a sign, and the size of a step.
fn exposure_steps(v: &Value, per_ev: i64, end: &str) -> Value {
    let steps = int(v * per_ev + if num_gt(v, 0) { 0.5 } else { -0.5 });
    if num_lt(&steps, -128) {
        return 1.into(); // (this is what ExifTool writes)
    }
    if num_gt(&steps, 127) { Undef } else { cat![pack!("c3", steps, 1, per_ev), end] }
}

/// The type of a lens in the usual order, for the names of the bits: "E VR" or "1 G VR". "E" stands for an
/// electromagnetic aperture.
fn lens_type(v: &Value, names: &[(i64, &str)]) -> Value {
    if !v.truthy() {
        return "AF".into();
    }
    let mut lens = re!(r"\bD G\b").replace(bits(v, names, 32).tr(",", "", "d"), "G");
    if let Some(rest) = re!(r" E\b").changed(&lens, "") {
        lens = re!("^(G )?").replace(rest, "E "); // (instead of "G")
    }
    match re!(" 1").changed(&lens, "") {
        Some(rest) => cat!["1 ", rest],
        None => lens,
    }
}

/// The first digits of a text, for the inverse conversion of numbers with a unit.
pub fn first_number(v: &Value, cx: &mut Cx<'_>) -> Value {
    re!(r"(\d+)").captures(v).map_or_else(|| cx.given_name(), |c| c[1].clone())
}
