// SPDX-License-Identifier: GPL-3.0-or-later
//! Canon EXIF maker notes tags.

use super::{canon_custom, canon_vrd, exif, gps, print_date, Cx};
use super::def::{choice, id, info, key, tag, Conv, Data, Lookup, Names, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::tiff::{process_exif, write_tiff};
use crate::formats::canon::{
    camera_iso, canon_ev, canon_ev_inv, curve, curve_len, find_firm_ver, move_to_curve, print_af_points_1d,
    print_focal_range, process_cmt3, process_ctmd, process_exif_info, process_filters, process_serial_data,
    process_vignetting_corr, read_odd, swap_words, validate, validate_af_info, write_canon, write_vignetting_corr,
};
use crate::formats::canon::af::{tracking_history, tracking_history_128};
use crate::formats::canon_vrd::write_canon_dr4;
use crate::formats::exif::{convert_fraction, print_exposure_time, print_f_number, print_fraction, print_parameter};
use crate::value::*;
use crate::write::exif::check_exif;
use crate::write::quicktime::write_quicktime;

/// Note: Removed 'USM' from 'L' lenses since it is redundant.
pub static CANON_LENS_TYPES: Lookup = Lookup {
    numbers: &[
        (-1, "n/a"),
        (1, "Canon EF 50mm f/1.8"),
        (2, "Canon EF 28mm f/2.8 or Sigma Lens"),
        (3, "Canon EF 135mm f/2.8 Soft"),
        (4, "Canon EF 35-105mm f/3.5-4.5 or Sigma Lens"),
        (5, "Canon EF 35-70mm f/3.5-4.5"),
        (6, "Canon EF 28-70mm f/3.5-4.5 or Sigma or Tokina Lens"),
        (7, "Canon EF 100-300mm f/5.6L"),
        (8, "Canon EF 100-300mm f/5.6 or Sigma or Tokina Lens"),
        (9, "Canon EF 70-210mm f/4"),
        (10, "Canon EF 50mm f/2.5 Macro or Sigma Lens"),
        (11, "Canon EF 35mm f/2"),
        (13, "Canon EF 15mm f/2.8 Fisheye"),
        (14, "Canon EF 50-200mm f/3.5-4.5L"),
        (15, "Canon EF 50-200mm f/3.5-4.5"),
        (16, "Canon EF 35-135mm f/3.5-4.5"),
        (17, "Canon EF 35-70mm f/3.5-4.5A"),
        (18, "Canon EF 28-70mm f/3.5-4.5"),
        (20, "Canon EF 100-200mm f/4.5A"),
        (21, "Canon EF 80-200mm f/2.8L"),
        (22, "Canon EF 20-35mm f/2.8L or Tokina Lens"),
        (23, "Canon EF 35-105mm f/3.5-4.5"),
        (24, "Canon EF 35-80mm f/4-5.6 Power Zoom"),
        (25, "Canon EF 35-80mm f/4-5.6 Power Zoom"),
        (26, "Canon EF 100mm f/2.8 Macro or Other Lens"),
        (27, "Canon EF 35-80mm f/4-5.6"),
        (28, "Canon EF 80-200mm f/4.5-5.6 or Tamron Lens"),
        (29, "Canon EF 50mm f/1.8 II"),
        (30, "Canon EF 35-105mm f/4.5-5.6"),
        (31, "Canon EF 75-300mm f/4-5.6 or Tamron Lens"),
        (32, "Canon EF 24mm f/2.8 or Sigma Lens"),
        (33, "Voigtlander or Carl Zeiss Lens"),
        (35, "Canon EF 35-80mm f/4-5.6"),
        (36, "Canon EF 38-76mm f/4.5-5.6"),
        (37, "Canon EF 35-80mm f/4-5.6 or Tamron Lens"),
        (38, "Canon EF 80-200mm f/4.5-5.6 II"),
        (39, "Canon EF 75-300mm f/4-5.6"),
        (40, "Canon EF 28-80mm f/3.5-5.6"),
        (41, "Canon EF 28-90mm f/4-5.6"),
        (42, "Canon EF 28-200mm f/3.5-5.6 or Tamron Lens"),
        (43, "Canon EF 28-105mm f/4-5.6"),
        (44, "Canon EF 90-300mm f/4.5-5.6"),
        (45, "Canon EF-S 18-55mm f/3.5-5.6 [II]"),
        (46, "Canon EF 28-90mm f/4-5.6"),
        (47, "Zeiss Milvus 35mm f/2 or 50mm f/2"),
        (48, "Canon EF-S 18-55mm f/3.5-5.6 IS"),
        (49, "Canon EF-S 55-250mm f/4-5.6 IS"),
        (50, "Canon EF-S 18-200mm f/3.5-5.6 IS"),
        (51, "Canon EF-S 18-135mm f/3.5-5.6 IS"),
        (52, "Canon EF-S 18-55mm f/3.5-5.6 IS II"),
        (53, "Canon EF-S 18-55mm f/3.5-5.6 III"),
        (54, "Canon EF-S 55-250mm f/4-5.6 IS II"),
        (60, "Irix 11mm f/4 or 15mm f/2.4"),
        (63, "Irix 30mm F1.4 Dragonfly"),
        (80, "Canon TS-E 50mm f/2.8L Macro"),
        (81, "Canon TS-E 90mm f/2.8L Macro"),
        (82, "Canon TS-E 135mm f/4L Macro"),
        (94, "Canon TS-E 17mm f/4L"),
        (95, "Canon TS-E 24mm f/3.5L II"),
        (103, "Samyang AF 14mm f/2.8 EF or Rokinon Lens"),
        (106, "Rokinon SP / Samyang XP 35mm f/1.2"),
        (112, "Sigma 28mm f/1.5 FF High-speed Prime or other Sigma Lens"),
        (117, "Tamron 35-150mm f/2.8-4.0 Di VC OSD (A043) or other Tamron Lens"),
        (124, "Canon MP-E 65mm f/2.8 1-5x Macro Photo"),
        (125, "Canon TS-E 24mm f/3.5L"),
        (126, "Canon TS-E 45mm f/2.8"),
        (127, "Canon TS-E 90mm f/2.8 or Tamron Lens"),
        (129, "Canon EF 300mm f/2.8L USM"),
        (130, "Canon EF 50mm f/1.0L USM"),
        (131, "Canon EF 28-80mm f/2.8-4L USM or Sigma Lens"),
        (132, "Canon EF 1200mm f/5.6L USM"),
        (134, "Canon EF 600mm f/4L IS USM"),
        (135, "Canon EF 200mm f/1.8L USM"),
        (136, "Canon EF 300mm f/2.8L USM"),
        (137, "Canon EF 85mm f/1.2L USM or Sigma or Tamron Lens"),
        (138, "Canon EF 28-80mm f/2.8-4L"),
        (139, "Canon EF 400mm f/2.8L USM"),
        (140, "Canon EF 500mm f/4.5L USM"),
        (141, "Canon EF 500mm f/4.5L USM"),
        (142, "Canon EF 300mm f/2.8L IS USM"),
        (143, "Canon EF 500mm f/4L IS USM or Sigma Lens"),
        (144, "Canon EF 35-135mm f/4-5.6 USM"),
        (145, "Canon EF 100-300mm f/4.5-5.6 USM"),
        (146, "Canon EF 70-210mm f/3.5-4.5 USM"),
        (147, "Canon EF 35-135mm f/4-5.6 USM"),
        (148, "Canon EF 28-80mm f/3.5-5.6 USM"),
        (149, "Canon EF 100mm f/2 USM"),
        (150, "Canon EF 14mm f/2.8L USM or Sigma Lens"),
        (151, "Canon EF 200mm f/2.8L USM"),
        (152, "Canon EF 300mm f/4L IS USM or Sigma Lens"),
        (153, "Canon EF 35-350mm f/3.5-5.6L USM or Sigma or Tamron Lens"),
        (154, "Canon EF 20mm f/2.8 USM or Zeiss Lens"),
        (155, "Canon EF 85mm f/1.8 USM or Sigma Lens"),
        (156, "Canon EF 28-105mm f/3.5-4.5 USM or Tamron Lens"),
        (160, "Canon EF 20-35mm f/3.5-4.5 USM or Tamron or Tokina Lens"),
        (161, "Canon EF 28-70mm f/2.8L USM or Other Lens"),
        (162, "Canon EF 200mm f/2.8L USM"),
        (163, "Canon EF 300mm f/4L"),
        (164, "Canon EF 400mm f/5.6L"),
        (165, "Canon EF 70-200mm f/2.8L USM"),
        (166, "Canon EF 70-200mm f/2.8L USM + 1.4x"),
        (167, "Canon EF 70-200mm f/2.8L USM + 2x"),
        (168, "Canon EF 28mm f/1.8 USM or Sigma Lens"),
        (169, "Canon EF 17-35mm f/2.8L USM or Sigma Lens"),
        (170, "Canon EF 200mm f/2.8L II USM or Sigma Lens"),
        (171, "Canon EF 300mm f/4L USM"),
        (172, "Canon EF 400mm f/5.6L USM or Sigma Lens"),
        (173, "Canon EF 180mm Macro f/3.5L USM or Sigma Lens"),
        (174, "Canon EF 135mm f/2L USM or Other Lens"),
        (175, "Canon EF 400mm f/2.8L USM"),
        (176, "Canon EF 24-85mm f/3.5-4.5 USM"),
        (177, "Canon EF 300mm f/4L IS USM"),
        (178, "Canon EF 28-135mm f/3.5-5.6 IS"),
        (179, "Canon EF 24mm f/1.4L USM"),
        (180, "Canon EF 35mm f/1.4L USM or Other Lens"),
        (181, "Canon EF 100-400mm f/4.5-5.6L IS USM + 1.4x or Sigma Lens"),
        (182, "Canon EF 100-400mm f/4.5-5.6L IS USM + 2x or Sigma Lens"),
        (183, "Canon EF 100-400mm f/4.5-5.6L IS USM or Sigma Lens"),
        (184, "Canon EF 400mm f/2.8L USM + 2x"),
        (185, "Canon EF 600mm f/4L IS USM"),
        (186, "Canon EF 70-200mm f/4L USM"),
        (187, "Canon EF 70-200mm f/4L USM + 1.4x"),
        (188, "Canon EF 70-200mm f/4L USM + 2x"),
        (189, "Canon EF 70-200mm f/4L USM + 2.8x"),
        (190, "Canon EF 100mm f/2.8 Macro USM"),
        (191, "Canon EF 400mm f/4 DO IS or Sigma Lens"),
        (193, "Canon EF 35-80mm f/4-5.6 USM"),
        (194, "Canon EF 80-200mm f/4.5-5.6 USM"),
        (195, "Canon EF 35-105mm f/4.5-5.6 USM"),
        (196, "Canon EF 75-300mm f/4-5.6 USM"),
        (197, "Canon EF 75-300mm f/4-5.6 IS USM or Sigma Lens"),
        (198, "Canon EF 50mm f/1.4 USM or Other Lens"),
        (199, "Canon EF 28-80mm f/3.5-5.6 USM"),
        (200, "Canon EF 75-300mm f/4-5.6 USM"),
        (201, "Canon EF 28-80mm f/3.5-5.6 USM"),
        (202, "Canon EF 28-80mm f/3.5-5.6 USM IV"),
        (208, "Canon EF 22-55mm f/4-5.6 USM"),
        (209, "Canon EF 55-200mm f/4.5-5.6"),
        (210, "Canon EF 28-90mm f/4-5.6 USM"),
        (211, "Canon EF 28-200mm f/3.5-5.6 USM"),
        (212, "Canon EF 28-105mm f/4-5.6 USM"),
        (213, "Canon EF 90-300mm f/4.5-5.6 USM or Tamron Lens"),
        (214, "Canon EF-S 18-55mm f/3.5-5.6 USM"),
        (215, "Canon EF 55-200mm f/4.5-5.6 II USM"),
        (217, "Tamron AF 18-270mm f/3.5-6.3 Di II VC PZD"),
        (220, "Yongnuo YN 50mm f/1.8"),
        (224, "Canon EF 70-200mm f/2.8L IS USM"),
        (225, "Canon EF 70-200mm f/2.8L IS USM + 1.4x"),
        (226, "Canon EF 70-200mm f/2.8L IS USM + 2x"),
        (227, "Canon EF 70-200mm f/2.8L IS USM + 2.8x"),
        (228, "Canon EF 28-105mm f/3.5-4.5 USM"),
        (229, "Canon EF 16-35mm f/2.8L USM"),
        (230, "Canon EF 24-70mm f/2.8L USM"),
        (231, "Canon EF 17-40mm f/4L USM or Sigma Lens"),
        (232, "Canon EF 70-300mm f/4.5-5.6 DO IS USM"),
        (233, "Canon EF 28-300mm f/3.5-5.6L IS USM"),
        (234, "Canon EF-S 17-85mm f/4-5.6 IS USM or Tokina Lens"),
        (235, "Canon EF-S 10-22mm f/3.5-4.5 USM"),
        (236, "Canon EF-S 60mm f/2.8 Macro USM"),
        (237, "Canon EF 24-105mm f/4L IS USM"),
        (238, "Canon EF 70-300mm f/4-5.6 IS USM"),
        (239, "Canon EF 85mm f/1.2L II USM or Rokinon Lens"),
        (240, "Canon EF-S 17-55mm f/2.8 IS USM or Sigma Lens"),
        (241, "Canon EF 50mm f/1.2L USM"),
        (242, "Canon EF 70-200mm f/4L IS USM"),
        (243, "Canon EF 70-200mm f/4L IS USM + 1.4x"),
        (244, "Canon EF 70-200mm f/4L IS USM + 2x"),
        (245, "Canon EF 70-200mm f/4L IS USM + 2.8x"),
        (246, "Canon EF 16-35mm f/2.8L II USM"),
        (247, "Canon EF 14mm f/2.8L II USM"),
        (248, "Canon EF 200mm f/2L IS USM or Sigma Lens"),
        (249, "Canon EF 800mm f/5.6L IS USM"),
        (250, "Canon EF 24mm f/1.4L II USM or Sigma Lens"),
        (251, "Canon EF 70-200mm f/2.8L IS II USM"),
        (252, "Canon EF 70-200mm f/2.8L IS II USM + 1.4x"),
        (253, "Canon EF 70-200mm f/2.8L IS II USM + 2x"),
        (254, "Canon EF 100mm f/2.8L Macro IS USM or Tamron Lens"),
        (255, "Sigma 24-105mm f/4 DG OS HSM | A or Other Lens"),
        (368, "Sigma 14-24mm f/2.8 DG HSM | A or other Sigma Lens"),
        (488, "Canon EF-S 15-85mm f/3.5-5.6 IS USM"),
        (489, "Canon EF 70-300mm f/4-5.6L IS USM"),
        (490, "Canon EF 8-15mm f/4L Fisheye USM"),
        (491, "Canon EF 300mm f/2.8L IS II USM or Tamron Lens"),
        (492, "Canon EF 400mm f/2.8L IS II USM"),
        (493, "Canon EF 500mm f/4L IS II USM or EF 24-105mm f4L IS USM"),
        (494, "Canon EF 600mm f/4L IS II USM"),
        (495, "Canon EF 24-70mm f/2.8L II USM or Sigma Lens"),
        (496, "Canon EF 200-400mm f/4L IS USM"),
        (499, "Canon EF 200-400mm f/4L IS USM + 1.4x"),
        (502, "Canon EF 28mm f/2.8 IS USM or Tamron Lens"),
        (503, "Canon EF 24mm f/2.8 IS USM"),
        (504, "Canon EF 24-70mm f/4L IS USM"),
        (505, "Canon EF 35mm f/2 IS USM"),
        (506, "Canon EF 400mm f/4 DO IS II USM"),
        (507, "Canon EF 16-35mm f/4L IS USM"),
        (508, "Canon EF 11-24mm f/4L USM or Tamron Lens"),
        (624, "Sigma 70-200mm f/2.8 DG OS HSM | S or other Sigma Lens"),
        (747, "Canon EF 100-400mm f/4.5-5.6L IS II USM or Tamron Lens"),
        (748, "Canon EF 100-400mm f/4.5-5.6L IS II USM + 1.4x or Tamron Lens"),
        (749, "Canon EF 100-400mm f/4.5-5.6L IS II USM + 2x or Tamron Lens"),
        (750, "Canon EF 35mm f/1.4L II USM or Tamron Lens"),
        (751, "Canon EF 16-35mm f/2.8L III USM"),
        (752, "Canon EF 24-105mm f/4L IS II USM"),
        (753, "Canon EF 85mm f/1.4L IS USM"),
        (754, "Canon EF 70-200mm f/4L IS II USM"),
        (757, "Canon EF 400mm f/2.8L IS III USM"),
        (758, "Canon EF 600mm f/4L IS III USM"),
        (923, "Meike/SKY 85mm f/1.8 DCM"),
        (1136, "Sigma 24-70mm f/2.8 DG OS HSM | A"),
        (4142, "Canon EF-S 18-135mm f/3.5-5.6 IS STM"),
        (4143, "Canon EF-M 18-55mm f/3.5-5.6 IS STM or Tamron Lens"),
        (4144, "Canon EF 40mm f/2.8 STM"),
        (4145, "Canon EF-M 22mm f/2 STM"),
        (4146, "Canon EF-S 18-55mm f/3.5-5.6 IS STM"),
        (4147, "Canon EF-M 11-22mm f/4-5.6 IS STM"),
        (4148, "Canon EF-S 55-250mm f/4-5.6 IS STM"),
        (4149, "Canon EF-M 55-200mm f/4.5-6.3 IS STM"),
        (4150, "Canon EF-S 10-18mm f/4.5-5.6 IS STM"),
        (4152, "Canon EF 24-105mm f/3.5-5.6 IS STM"),
        (4153, "Canon EF-M 15-45mm f/3.5-6.3 IS STM"),
        (4154, "Canon EF-S 24mm f/2.8 STM"),
        (4155, "Canon EF-M 28mm f/3.5 Macro IS STM"),
        (4156, "Canon EF 50mm f/1.8 STM"),
        (4157, "Canon EF-M 18-150mm f/3.5-6.3 IS STM"),
        (4158, "Canon EF-S 18-55mm f/4-5.6 IS STM"),
        (4159, "Canon EF-M 32mm f/1.4 STM"),
        (4160, "Canon EF-S 35mm f/2.8 Macro IS STM"),
        (4208, "Sigma 56mm f/1.4 DC DN | C or other Sigma Lens"),
        (4464, "Sigma 18-50mm F2.8 DC DN | C"),
        (4976, "Sigma 16-300mm F3.5-6.7 DC OS | C"),
        (6512, "Sigma 12mm F1.4 DC | C"),
        (36910, "Canon EF 70-300mm f/4-5.6 IS II USM"),
        (36912, "Canon EF-S 18-135mm f/3.5-5.6 IS USM"),
        (61182, "Canon RF 50mm F1.2L USM or other Canon RF Lens"),
        (61491, "Canon CN-E 14mm T3.1 L F"),
        (61492, "Canon CN-E 24mm T1.5 L F"),
        (61494, "Canon CN-E 85mm T1.3 L F"),
        (61495, "Canon CN-E 135mm T2.2 L F"),
        (61496, "Canon CN-E 35mm T1.5 L F"),
        (65535, "n/a"),
    ],
    texts: &[
        ("10.1", "Sigma 50mm f/2.8 EX"),
        ("10.2", "Sigma 28mm f/1.8"),
        ("10.3", "Sigma 105mm f/2.8 Macro EX"),
        ("10.4", "Sigma 70mm f/2.8 EX DG Macro EF"),
        ("103.1", "Rokinon SP 14mm f/2.4"),
        ("103.2", "Rokinon AF 14mm f/2.8 EF"),
        ("112.1", "Sigma 40mm f/1.5 FF High-speed Prime"),
        ("112.2", "Sigma 105mm f/1.5 FF High-speed Prime"),
        ("117.1", "Tamron SP 35mm f/1.4 Di USD (F045)"),
        ("127.1", "Tamron 18-200mm f/3.5-6.3 Di II VC (B018)"),
        ("131.1", "Sigma 8mm f/3.5 EX DG Circular Fisheye"),
        ("131.2", "Sigma 17-35mm f/2.8-4 EX DG Aspherical HSM"),
        ("131.3", "Sigma 17-70mm f/2.8-4.5 DC Macro"),
        ("131.4", "Sigma APO 50-150mm f/2.8 [II] EX DC HSM"),
        ("131.5", "Sigma APO 120-300mm f/2.8 EX DG HSM"),
        ("131.6", "Sigma 4.5mm f/2.8 EX DC HSM Circular Fisheye"),
        ("131.7", "Sigma 70-200mm f/2.8 APO EX HSM"),
        ("131.8", "Sigma 28-70mm f/2.8-4 DG"),
        ("136.1", "Tamron SP 15-30mm f/2.8 Di VC USD (A012)"),
        ("137.1", "Sigma 18-50mm f/2.8-4.5 DC OS HSM"),
        ("137.10", "Sigma 8-16mm f/4.5-5.6 DC HSM"),
        ("137.11", "Tamron SP 17-50mm f/2.8 XR Di II VC (B005)"),
        ("137.12", "Tamron SP 60mm f/2 Macro Di II (G005)"),
        ("137.13", "Sigma 10-20mm f/3.5 EX DC HSM"),
        ("137.14", "Tamron SP 24-70mm f/2.8 Di VC USD"),
        ("137.15", "Sigma 18-35mm f/1.8 DC HSM"),
        ("137.16", "Sigma 12-24mm f/4.5-5.6 DG HSM II"),
        ("137.17", "Sigma 70-300mm f/4-5.6 DG OS"),
        ("137.2", "Sigma 50-200mm f/4-5.6 DC OS HSM"),
        ("137.3", "Sigma 18-250mm f/3.5-6.3 DC OS HSM"),
        ("137.4", "Sigma 24-70mm f/2.8 IF EX DG HSM"),
        ("137.5", "Sigma 18-125mm f/3.8-5.6 DC OS HSM"),
        ("137.6", "Sigma 17-70mm f/2.8-4 DC Macro OS HSM | C"),
        ("137.7", "Sigma 17-50mm f/2.8 OS HSM"),
        ("137.8", "Sigma 18-200mm f/3.5-6.3 DC OS HSM [II]"),
        ("137.9", "Tamron AF 18-270mm f/3.5-6.3 Di II VC PZD (B008)"),
        ("143.1", "Sigma 17-70mm f/2.8-4 DC Macro OS HSM"),
        ("150.1", "Sigma 20mm EX f/1.8"),
        ("150.2", "Sigma 30mm f/1.4 DC HSM"),
        ("150.3", "Sigma 24mm f/1.8 DG Macro EX"),
        ("150.4", "Sigma 28mm f/1.8 DG Macro EX"),
        ("150.5", "Sigma 18-35mm f/1.8 DC HSM | A"),
        ("152.1", "Sigma 12-24mm f/4.5-5.6 EX DG ASPHERICAL HSM"),
        ("152.2", "Sigma 14mm f/2.8 EX Aspherical HSM"),
        ("152.3", "Sigma 10-20mm f/4-5.6"),
        ("152.4", "Sigma 100-300mm f/4"),
        ("152.5", "Sigma 300-800mm f/5.6 APO EX DG HSM"),
        ("153.1", "Sigma 50-500mm f/4-6.3 APO HSM EX"),
        ("153.2", "Tamron AF 28-300mm f/3.5-6.3 XR LD Aspherical [IF] Macro"),
        ("153.3", "Tamron AF 18-200mm f/3.5-6.3 XR Di II LD Aspherical [IF] Macro (A14)"),
        ("153.4", "Tamron 18-250mm f/3.5-6.3 Di II LD Aspherical [IF] Macro"),
        ("154.1", "Zeiss Milvus 21mm f/2.8"),
        ("154.2", "Zeiss Milvus 15mm f/2.8 ZE"),
        ("154.3", "Zeiss Milvus 18mm f/2.8 ZE"),
        ("155.1", "Sigma 14mm f/1.8 DG HSM | A"),
        ("156.1", "Tamron SP 70-300mm f/4-5.6 Di VC USD (A005)"),
        ("156.2", "Tamron SP AF 28-105mm f/2.8 LD Aspherical IF (176D)"),
        ("160.1", "Tamron AF 19-35mm f/3.5-4.5"),
        ("160.2", "Tokina AT-X 124 AF Pro DX 12-24mm f/4"),
        ("160.3", "Tokina AT-X 107 AF DX 10-17mm f/3.5-4.5 Fisheye"),
        ("160.4", "Tokina AT-X 116 AF Pro DX 11-16mm f/2.8"),
        ("160.5", "Tokina AT-X 11-20 F2.8 PRO DX Aspherical 11-20mm f/2.8"),
        ("161.1", "Sigma 24-70mm f/2.8 EX"),
        ("161.2", "Sigma 28-70mm f/2.8 EX"),
        ("161.3", "Sigma 24-60mm f/2.8 EX DG"),
        ("161.4", "Tamron AF 17-50mm f/2.8 Di-II LD Aspherical"),
        ("161.5", "Tamron 90mm f/2.8"),
        ("161.6", "Tamron SP AF 17-35mm f/2.8-4 Di LD Aspherical IF (A05)"),
        ("161.7", "Tamron SP AF 28-75mm f/2.8 XR Di LD Aspherical [IF] Macro"),
        ("161.8", "Tokina AT-X 24-70mm f/2.8 PRO FX (IF)"),
        ("168.1", "Sigma 50-100mm f/1.8 DC HSM | A"),
        ("169.1", "Sigma 18-200mm f/3.5-6.3 DC OS"),
        ("169.2", "Sigma 15-30mm f/3.5-4.5 EX DG Aspherical"),
        ("169.3", "Sigma 18-50mm f/2.8 Macro"),
        ("169.4", "Sigma 50mm f/1.4 EX DG HSM"),
        ("169.5", "Sigma 85mm f/1.4 EX DG HSM"),
        ("169.6", "Sigma 30mm f/1.4 EX DC HSM"),
        ("169.7", "Sigma 35mm f/1.4 DG HSM"),
        ("169.8", "Sigma 35mm f/1.5 FF High-Speed Prime | 017"),
        ("169.9", "Sigma 70mm f/2.8 Macro EX DG"),
        ("170.1", "Sigma 300mm f/2.8 APO EX DG HSM"),
        ("170.2", "Sigma 800mm f/5.6 APO EX DG HSM"),
        ("172.1", "Sigma 150-600mm f/5-6.3 DG OS HSM | S"),
        ("172.2", "Sigma 500mm f/4.5 APO EX DG HSM"),
        ("173.1", "Sigma 180mm EX HSM Macro f/3.5"),
        ("173.2", "Sigma APO Macro 150mm f/2.8 EX DG HSM"),
        ("173.3", "Sigma 10mm f/2.8 EX DC Fisheye"),
        ("173.4", "Sigma 15mm f/2.8 EX DG Diagonal Fisheye"),
        ("173.5", "Venus Laowa 100mm F2.8 2X Ultra Macro APO"),
        ("174.1", "Sigma 70-200mm f/2.8 EX DG APO OS HSM"),
        ("174.2", "Sigma 50-500mm f/4.5-6.3 APO DG OS HSM"),
        ("174.3", "Sigma 150-500mm f/5-6.3 APO DG OS HSM"),
        ("174.4", "Zeiss Milvus 100mm f/2 Makro"),
        ("174.5", "Sigma APO 50-150mm f/2.8 EX DC OS HSM"),
        ("174.6", "Sigma APO 120-300mm f/2.8 EX DG OS HSM"),
        ("174.7", "Sigma 120-300mm f/2.8 DG OS HSM S013"),
        ("174.8", "Sigma 120-400mm f/4.5-5.6 APO DG OS HSM"),
        ("174.9", "Sigma 200-500mm f/2.8 APO EX DG"),
        ("180.1", "Sigma 50mm f/1.4 DG HSM | A"),
        ("180.10", "Sigma 20mm f/1.4 DG HSM | A"),
        ("180.2", "Sigma 24mm f/1.4 DG HSM | A"),
        ("180.3", "Zeiss Milvus 50mm f/1.4"),
        ("180.4", "Zeiss Milvus 85mm f/1.4"),
        ("180.5", "Zeiss Otus 28mm f/1.4 ZE"),
        ("180.6", "Sigma 24mm f/1.5 FF High-Speed Prime | 017"),
        ("180.7", "Sigma 50mm f/1.5 FF High-Speed Prime | 017"),
        ("180.8", "Sigma 85mm f/1.5 FF High-Speed Prime | 017"),
        ("180.9", "Tokina Opera 50mm f/1.4 FF"),
        ("181.1", "Sigma 150-600mm f/5-6.3 DG OS HSM | S + 1.4x"),
        ("182.1", "Sigma 150-600mm f/5-6.3 DG OS HSM | S + 2x"),
        ("183.1", "Sigma 150mm f/2.8 EX DG OS HSM APO Macro"),
        ("183.2", "Sigma 105mm f/2.8 EX DG OS HSM Macro"),
        ("183.3", "Sigma 180mm f/2.8 EX DG OS HSM APO Macro"),
        ("183.4", "Sigma 150-600mm f/5-6.3 DG OS HSM | C"),
        ("183.5", "Sigma 150-600mm f/5-6.3 DG OS HSM | S"),
        ("183.6", "Sigma 100-400mm f/5-6.3 DG OS HSM"),
        ("183.7", "Sigma 180mm f/3.5 APO Macro EX DG IF HSM"),
        ("191.1", "Sigma 500mm f/4 DG OS HSM"),
        ("197.1", "Sigma 18-300mm f/3.5-6.3 DC Macro OS HSM"),
        ("198.1", "Zeiss Otus 55mm f/1.4 ZE"),
        ("198.2", "Zeiss Otus 85mm f/1.4 ZE"),
        ("198.3", "Zeiss Milvus 25mm f/1.4"),
        ("198.4", "Zeiss Otus 100mm f/1.4"),
        ("198.5", "Zeiss Milvus 35mm f/1.4 ZE"),
        ("198.6", "Yongnuo YN 35mm f/2"),
        ("2.1", "Sigma 24mm f/2.8 Super Wide II"),
        ("213.1", "Tamron SP 150-600mm f/5-6.3 Di VC USD (A011)"),
        ("213.2", "Tamron 16-300mm f/3.5-6.3 Di II VC PZD Macro (B016)"),
        ("213.3", "Tamron SP 35mm f/1.8 Di VC USD (F012)"),
        ("213.4", "Tamron SP 45mm f/1.8 Di VC USD (F013)"),
        ("213.5", "Tamron SP 85mm f/1.8 Di VC USD (F012)"),
        ("22.1", "Tokina AT-X 280 AF Pro 28-80mm f/2.8 Aspherical"),
        ("231.1", "Sigma 12-24mm f/4 DG HSM A016"),
        ("234.1", "Tokina AT-X 12-28 PRO DX 12-28mm f/4"),
        ("239.1", "Rokinon SP 85mm f/1.2"),
        ("240.1", "Sigma 17-50mm f/2.8 EX DC OS HSM"),
        ("248.1", "Sigma 24-35mm f/2 DG HSM | A"),
        ("248.2", "Sigma 135mm f/2 FF High-Speed Prime | 017"),
        ("248.3", "Sigma 24-35mm f/2.2 FF Zoom | 017"),
        ("248.4", "Sigma 135mm f/1.8 DG HSM A017"),
        ("250.1", "Sigma 20mm f/1.4 DG HSM | A"),
        ("250.2", "Sigma 20mm f/1.5 FF High-Speed Prime | 017"),
        ("250.3", "Tokina Opera 16-28mm f/2.8 FF"),
        ("250.4", "Sigma 85mm f/1.4 DG HSM A016"),
        ("251.1", "Canon EF 70-200mm f/2.8L IS III USM"),
        ("252.1", "Canon EF 70-200mm f/2.8L IS III USM + 1.4x"),
        ("253.1", "Canon EF 70-200mm f/2.8L IS III USM + 2x"),
        ("254.1", "Tamron SP 90mm f/2.8 Di VC USD 1:1 Macro (F017)"),
        ("255.1", "Sigma 180mm f/2.8 EX DG OS HSM APO Macro"),
        ("255.2", "Tamron SP 70-200mm f/2.8 Di VC USD"),
        ("255.3", "Yongnuo YN 50mm f/1.8"),
        ("26.1", "Cosina 100mm f/3.5 Macro AF"),
        ("26.2", "Tamron SP AF 90mm f/2.8 Di Macro"),
        ("26.3", "Tamron SP AF 180mm f/3.5 Di Macro"),
        ("26.4", "Carl Zeiss Planar T* 50mm f/1.4"),
        ("26.5", "Voigtlander APO Lanthar 125mm F2.5 SL Macro"),
        ("26.6", "Carl Zeiss Planar T 85mm f/1.4 ZE"),
        ("28.1", "Tamron SP AF 28-105mm f/2.8 LD Aspherical IF"),
        ("28.2", "Tamron SP AF 28-75mm f/2.8 XR Di LD Aspherical [IF] Macro"),
        ("28.3", "Tamron AF 70-300mm f/4-5.6 Di LD 1:2 Macro"),
        ("28.4", "Tamron AF Aspherical 28-200mm f/3.8-5.6"),
        ("31.1", "Tamron SP AF 300mm f/2.8 LD IF"),
        ("32.1", "Sigma 15mm f/2.8 EX Fisheye"),
        ("33.1", "Voigtlander Ultron 40mm f/2 SLII Aspherical"),
        ("33.10", "Carl Zeiss Distagon T* 35mm f/1.4 ZE"),
        ("33.11", "Carl Zeiss Planar T* 50mm f/1.4 ZE"),
        ("33.12", "Carl Zeiss Makro-Planar T* 50mm f/2 ZE"),
        ("33.13", "Carl Zeiss Makro-Planar T* 100mm f/2 ZE"),
        ("33.14", "Carl Zeiss Apo-Sonnar T* 135mm f/2 ZE"),
        ("33.2", "Voigtlander Color Skopar 20mm f/3.5 SLII Aspherical"),
        ("33.3", "Voigtlander APO-Lanthar 90mm f/3.5 SLII Close Focus"),
        ("33.4", "Carl Zeiss Distagon T* 15mm f/2.8 ZE"),
        ("33.5", "Carl Zeiss Distagon T* 18mm f/3.5 ZE"),
        ("33.6", "Carl Zeiss Distagon T* 21mm f/2.8 ZE"),
        ("33.7", "Carl Zeiss Distagon T* 25mm f/2 ZE"),
        ("33.8", "Carl Zeiss Distagon T* 28mm f/2 ZE"),
        ("33.9", "Carl Zeiss Distagon T* 35mm f/2 ZE"),
        ("368.1", "Sigma 20mm f/1.4 DG HSM | A"),
        ("368.10", "Sigma 35mm f/1.4 DG HSM | A"),
        ("368.11", "Sigma 70mm f/2.8 DG Macro"),
        ("368.12", "Sigma 18-35mm f/1.8 DC HSM | A"),
        ("368.13", "Sigma 24-105mm f/4 DG OS HSM | A"),
        ("368.14", "Sigma 18-300mm f/3.5-6.3 DC Macro OS HSM | C"),
        ("368.15", "Sigma 24mm F1.4 DG HSM | A"),
        ("368.16", "Sigma 100-400mm f/5-6.3 DG OS HSM | C"),
        ("368.17", "Sigma 100-400mm f/5-6.3 DG OS HSM | C + 1.4x"),
        ("368.2", "Sigma 50mm f/1.4 DG HSM | A"),
        ("368.3", "Sigma 40mm f/1.4 DG HSM | A"),
        ("368.4", "Sigma 60-600mm f/4.5-6.3 DG OS HSM | S"),
        ("368.5", "Sigma 28mm f/1.4 DG HSM | A"),
        ("368.6", "Sigma 150-600mm f/5-6.3 DG OS HSM | S"),
        ("368.7", "Sigma 85mm f/1.4 DG HSM | A"),
        ("368.8", "Sigma 105mm f/1.4 DG HSM"),
        ("368.9", "Sigma 14-24mm f/2.8 DG HSM"),
        ("37.1", "Tamron 70-200mm f/2.8 Di LD IF Macro"),
        ("37.2", "Tamron AF 28-300mm f/3.5-6.3 XR Di VC LD Aspherical [IF] Macro (A20)"),
        ("37.3", "Tamron SP AF 17-50mm f/2.8 XR Di II VC LD Aspherical [IF]"),
        ("37.4", "Tamron AF 18-270mm f/3.5-6.3 Di II VC LD Aspherical [IF] Macro"),
        ("4.1", "Sigma UC Zoom 35-135mm f/4-5.6"),
        ("4143.1", "Tamron 18-200mm f/3.5-6.3 Di III VC"),
        ("42.1", "Tamron AF 28-300mm f/3.5-6.3 XR Di VC LD Aspherical [IF] Macro (A20)"),
        ("4208.1", "Sigma 30mm F1.4 DC DN | C"),
        ("4208.2", "Sigma 16mm F1.4 DC DN | C"),
        ("47.1", "Zeiss Milvus 50mm f/2 Makro"),
        ("47.2", "Zeiss Milvus 135mm f/2 ZE"),
        ("491.1", "Tamron SP 70-200mm f/2.8 Di VC USD G2 (A025)"),
        ("491.2", "Tamron 18-400mm f/3.5-6.3 Di II VC HLD (B028)"),
        ("491.3", "Tamron 100-400mm f/4.5-6.3 Di VC USD (A035)"),
        ("491.4", "Tamron 70-210mm f/4 Di VC USD (A034)"),
        ("491.5", "Tamron 70-210mm f/4 Di VC USD (A034) + 1.4x"),
        ("491.6", "Tamron SP 24-70mm f/2.8 Di VC USD G2 (A032)"),
        ("493.1", "Canon EF 24-105mm f/4L IS USM"),
        ("495.1", "Sigma 24-70mm f/2.8 DG OS HSM | A"),
        ("502.1", "Tamron 35mm f/1.8 Di VC USD (F012)"),
        ("508.1", "Tamron 10-24mm f/3.5-4.5 Di II VC HLD (B023)"),
        ("6.1", "Sigma 18-50mm f/3.5-5.6 DC"),
        ("6.2", "Sigma 18-125mm f/3.5-5.6 DC IF ASP"),
        ("6.3", "Tokina AF 193-2 19-35mm f/3.5-4.5"),
        ("6.4", "Sigma 28-80mm f/3.5-5.6 II Macro"),
        ("6.5", "Sigma 28-300mm f/3.5-6.3 DG Macro"),
        ("60.1", "Irix 15mm f/2.4"),
        ("61182.1", "Canon RF 24-105mm F4L IS USM"),
        ("61182.10", "Canon RF 85mm F2 MACRO IS STM"),
        ("61182.11", "Canon RF 600mm F11 IS STM"),
        ("61182.12", "Canon RF 600mm F11 IS STM + RF1.4x"),
        ("61182.13", "Canon RF 600mm F11 IS STM + RF2x"),
        ("61182.14", "Canon RF 800mm F11 IS STM"),
        ("61182.15", "Canon RF 800mm F11 IS STM + RF1.4x"),
        ("61182.16", "Canon RF 800mm F11 IS STM + RF2x"),
        ("61182.17", "Canon RF 24-105mm F4-7.1 IS STM"),
        ("61182.18", "Canon RF 100-500mm F4.5-7.1L IS USM"),
        ("61182.19", "Canon RF 100-500mm F4.5-7.1L IS USM + RF1.4x"),
        ("61182.2", "Canon RF 28-70mm F2L USM"),
        ("61182.20", "Canon RF 100-500mm F4.5-7.1L IS USM + RF2x"),
        ("61182.21", "Canon RF 70-200mm F4L IS USM"),
        ("61182.22", "Canon RF 100mm F2.8L MACRO IS USM"),
        ("61182.23", "Canon RF 50mm F1.8 STM"),
        ("61182.24", "Canon RF 14-35mm F4L IS USM"),
        ("61182.25", "Canon RF-S 18-45mm F4.5-6.3 IS STM"),
        ("61182.26", "Canon RF 100-400mm F5.6-8 IS USM"),
        ("61182.27", "Canon RF 100-400mm F5.6-8 IS USM + RF1.4x"),
        ("61182.28", "Canon RF 100-400mm F5.6-8 IS USM + RF2x"),
        ("61182.29", "Canon RF-S 18-150mm F3.5-6.3 IS STM"),
        ("61182.3", "Canon RF 35mm F1.8 MACRO IS STM"),
        ("61182.30", "Canon RF 24mm F1.8 MACRO IS STM"),
        ("61182.31", "Canon RF 16mm F2.8 STM"),
        ("61182.32", "Canon RF 400mm F2.8L IS USM"),
        ("61182.33", "Canon RF 400mm F2.8L IS USM + RF1.4x"),
        ("61182.34", "Canon RF 400mm F2.8L IS USM + RF2x"),
        ("61182.35", "Canon RF 600mm F4L IS USM"),
        ("61182.36", "Canon RF 600mm F4L IS USM + RF1.4x"),
        ("61182.37", "Canon RF 600mm F4L IS USM + RF2x"),
        ("61182.38", "Canon RF 800mm F5.6L IS USM"),
        ("61182.39", "Canon RF 800mm F5.6L IS USM + RF1.4x"),
        ("61182.4", "Canon RF 85mm F1.2L USM"),
        ("61182.40", "Canon RF 800mm F5.6L IS USM + RF2x"),
        ("61182.41", "Canon RF 1200mm F8L IS USM"),
        ("61182.42", "Canon RF 1200mm F8L IS USM + RF1.4x"),
        ("61182.43", "Canon RF 1200mm F8L IS USM + RF2x"),
        ("61182.44", "Canon RF 5.2mm F2.8L Dual Fisheye 3D VR"),
        ("61182.45", "Canon RF 15-30mm F4.5-6.3 IS STM"),
        ("61182.46", "Canon RF 135mm F1.8 L IS USM"),
        ("61182.47", "Canon RF 24-50mm F4.5-6.3 IS STM"),
        ("61182.48", "Canon RF-S 55-210mm F5-7.1 IS STM"),
        ("61182.49", "Canon RF 100-300mm F2.8L IS USM"),
        ("61182.5", "Canon RF 85mm F1.2L USM DS"),
        ("61182.50", "Canon RF 100-300mm F2.8L IS USM + RF1.4x"),
        ("61182.51", "Canon RF 100-300mm F2.8L IS USM + RF2x"),
        ("61182.52", "Canon RF 200-800mm F6.3-9 IS USM"),
        ("61182.53", "Canon RF 200-800mm F6.3-9 IS USM + RF1.4x"),
        ("61182.54", "Canon RF 200-800mm F6.3-9 IS USM + RF2x"),
        ("61182.55", "Canon RF 10-20mm F4 L IS STM"),
        ("61182.56", "Canon RF 28mm F2.8 STM"),
        ("61182.57", "Canon RF 24-105mm F2.8 L IS USM Z"),
        ("61182.58", "Canon RF-S 10-18mm F4.5-6.3 IS STM"),
        ("61182.59", "Canon RF 35mm F1.4 L VCM"),
        ("61182.6", "Canon RF 24-70mm F2.8L IS USM"),
        ("61182.60", "Canon RF-S 3.9mm F3.5 STM DUAL FISHEYE"),
        ("61182.61", "Canon RF 28-70mm F2.8 IS STM"),
        ("61182.62", "Canon RF 70-200mm F2.8 L IS USM Z"),
        ("61182.63", "Canon RF 70-200mm F2.8 L IS USM Z + RF1.4x"),
        ("61182.64", "Canon RF 70-200mm F2.8 L IS USM Z + RF2x"),
        ("61182.65", "Canon RF 16-28mm F2.8 IS STM"),
        ("61182.66", "Canon RF-S 14-30mm F4-6.3 IS STM PZ"),
        ("61182.67", "Canon RF 50mm F1.4 L VCM"),
        ("61182.68", "Canon RF 24mm F1.4 L VCM"),
        ("61182.69", "Canon RF 20mm F1.4 L VCM"),
        ("61182.7", "Canon RF 15-35mm F2.8L IS USM"),
        ("61182.70", "Canon RF 85mm F1.4 L VCM"),
        ("61182.71", "Canon RF 20-50mm F4 L IS USM PZ"),
        ("61182.72", "Canon RF 45mm F1.2 STM"),
        ("61182.73", "Canon RF 7-14mm F2.8-3.5 L FISHEYE STM"),
        ("61182.74", "Canon RF 14mm F1.4 L VCM"),
        ("61182.8", "Canon RF 24-240mm F4-6.3 IS USM"),
        ("61182.9", "Canon RF 70-200mm F2.8L IS USM"),
        ("624.1", "Sigma 150-600mm f/5-6.3 | C"),
        ("747.1", "Tamron SP 150-600mm f/5-6.3 Di VC USD G2"),
        ("748.1", "Tamron 100-400mm f/4.5-6.3 Di VC USD A035E + 1.4x"),
        ("748.2", "Tamron 70-210mm f/4 Di VC USD (A034) + 2x"),
        ("749.1", "Tamron 100-400mm f/4.5-6.3 Di VC USD A035E + 2x"),
        ("750.1", "Tamron SP 85mm f/1.8 Di VC USD (F016)"),
        ("750.2", "Tamron SP 45mm f/1.8 Di VC USD (F013)"),
        ("8.1", "Sigma 70-300mm f/4-5.6 [APO] DG Macro"),
        ("8.2", "Tokina AT-X 242 AF 24-200mm f/3.5-5.6"),
        ("9.1", "Sigma 55-200mm f/4-5.6 DC"),
    ],
    ..Lookup::EMPTY
};

/// AF configuration info (MakerNotes tag 0x4028)
pub static AF_CONFIG: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "AFConfigTool", &[
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
            PrintHex,
            PrintLookup(&Lookup {
                numbers: &[(0xb, "Case A"), (0x80000000, "n/a")],
                other: Some(|v, _, _| cat!["Case ", v]),
                ..Lookup::EMPTY
            }),
            PrintConvInv(|v, _| {
                if let Some(c) = re!(r"(\d+)").captures(v) { c[1].clone() } else { Value::Int(0x80000000) }
            }),
        ]),
        tag(2, "AFTrackingSensitivity", &[
            PrintHex,
            PrintLookup(&Lookup {
                numbers: &[(0x7f, "Auto"), (0x7fffffff, "n/a")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(3, "AFAccelDecelTracking", &[
            Description("AF Accel/Decel Tracking"),
            PrintHex,
            PrintLookup(&Lookup {
                numbers: &[(0x7f, "Auto"), (0x7fffffff, "n/a")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(4, "AFPointSwitching", &[PrintLookup(&Lookup {
            numbers: &[(2147483647, "n/a")],
            other: Some(|v, _, _| v.clone()),
            ..Lookup::EMPTY
        })]),
        tag(5, "AIServoFirstImage", &[PrintMap(&[
            (0, "Equal Priority"),
            (1, "Release Priority"),
            (2, "Focus Priority"),
        ])]),
        tag(6, "AIServoSecondImage", &[PrintMap(&[
            (0, "Equal Priority"),
            (1, "Release Priority"),
            (2, "Focus Priority"),
            (3, "Release High Priority"),
            (4, "Focus High Priority"),
        ])]),
        choice(id(7), &[
            info("USMLensElectronicMF", &[
                Condition(|cx| re!(r"EOS R\d").is_match(cx.model())),
                PrintMap(&[
                    (0, "Disable After One-Shot"),
                    (1, "One-Shot -> Enabled"),
                    (2, "One-Shot -> Enabled (magnify)"),
                    (3, "Disable in AF Mode"),
                ]),
            ]),
            info("USMLensElectronicMF", &[PrintMap(&[
                (0, "Enable After AF"),
                (1, "Disable After AF"),
                (2, "Disable in AF Mode"),
            ])]),
        ]),
        tag(8, "AFAssistBeam", &[PrintMap(&[
            (0, "Enable"),
            (1, "Disable"),
            (2, "IR AF Assist Beam Only"),
            (3, "LED AF Assist Beam Only"),
        ])]),
        tag(9, "OneShotAFRelease", &[PrintMap(&[(0, "Focus Priority"), (1, "Release Priority")])]),
        tag(10, "AutoAFPointSelEOSiTRAF", &[
            Condition(|cx| !cx.model().contains("5D ")),
            Description("Auto AF Point Sel EOS iTR AF"),
            PrintMap(&[(0, "Enable"), (1, "Disable")]),
        ]),
        tag(11, "LensDriveWhenAFImpossible", &[PrintMap(&[(0, "Continue Focus Search"), (1, "Stop Focus Search")])]),
        tag(12, "SelectAFAreaSelectionMode", &[PrintBits(&[
            (0, "Single-point AF"),
            (1, "Auto"),
            (2, "Zone AF"),
            (3, "AF Point Expansion (4 point)"),
            (4, "Spot AF"),
            (5, "AF Point Expansion (8 point)"),
        ])]),
        tag(13, "AFAreaSelectionMethod", &[PrintMap(&[(0, "M-Fn Button"), (1, "Main Dial")])]),
        tag(14, "OrientationLinkedAF", &[PrintMap(&[
            (0, "Same for Vert/Horiz Points"),
            (1, "Separate Vert/Horiz Points"),
            (2, "Separate Area+Points"),
        ])]),
        tag(15, "ManualAFPointSelPattern", &[PrintMap(&[(0, "Stops at AF Area Edges"), (1, "Continuous")])]),
        tag(16, "AFPointDisplayDuringFocus", &[PrintMap(&[
            (0, "Selected (constant)"),
            (1, "All (constant)"),
            (2, "Selected (pre-AF, focused)"),
            (3, "Selected (focused)"),
            (4, "Disabled"),
        ])]),
        tag(17, "VFDisplayIllumination", &[PrintMap(&[(0, "Auto"), (1, "Enable"), (2, "Disable")])]),
        tag(18, "AFStatusViewfinder", &[
            Condition(|cx| re!("EOS-1D X|EOS R").is_match(cx.model())),
            PrintMap(&[(0, "Show in Field of View"), (1, "Show Outside View")]),
        ]),
        tag(19, "InitialAFPointInServo", &[
            Condition(|cx| re!("EOS-1D X|EOS R").is_match(cx.model())),
            PrintMap(&[(0, "Initial AF Point Selected"), (1, "Manual AF Point"), (2, "Auto")]),
        ]),
        tag(20, "SubjectToDetect", &[PrintMap(&[
            (0, "None"),
            (1, "People"),
            (2, "Animals"),
            (3, "Vehicles"),
            (4, "Auto"),
        ])]),
        tag(21, "SubjectSwitching", &[PrintMap(&[
            (0, "Initial Priority"),
            (1, "On Subject"),
            (2, "Switch Subject"),
            (2147483647, "n/a"),
        ])]),
        tag(24, "EyeDetection", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "Left Eye"), (3, "Right Eye")])]),
        tag(26, "WholeAreaTracking", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(27, "ServoAFCharacteristics", &[PrintMap(&[(0, "Case Auto"), (1, "Case Manual")])]),
        tag(28, "CaseAutoSetting", &[PrintMap(&[
            (-1, "Locked On"),
            (0, "Standard"),
            (1, "Responsive"),
            (2147483647, "n/a"),
        ])]),
        tag(29, "ActionPriority", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(30, "SportEvents", &[PrintMap(&[(0, "Soccer"), (1, "Basketball"), (2, "Volleyball")])]),
    ],
    ..TableDef::binary_rw("Canon::AFConfig")
};

/// AF information (MakerNotes tag 0x12)
pub static AF_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_serial_data),
    format: "int16u",
    tags: &[
        tag(0x0000, "NumAFPoints", &[]),
        tag(0x0001, "ValidAFPoints", &[]),
        tag(0x0002, "CanonImageWidth", &[Group2("Image")]),
        tag(0x0003, "CanonImageHeight", &[Group2("Image")]),
        tag(0x0004, "AFImageWidth", &[]),
        tag(0x0005, "AFImageHeight", &[]),
        tag(0x0006, "AFAreaWidth", &[]),
        tag(0x0007, "AFAreaHeight", &[]),
        tag(0x0008, "AFAreaXPositions", &[FormatOf("int16s", |cx| cx.val[0].clone())]),
        tag(0x0009, "AFAreaYPositions", &[FormatOf("int16s", |cx| cx.val[0].clone())]),
        tag(0x000a, "AFPointsInFocus", &[
            FormatOf("int16s", |cx| int((&cx.val[0] + 15) / 16)),
            PrintConv(|v, _| bits(v, &[], 16)),
        ]),
        choice(id(0x000b), &[
            info("PrimaryAFPoint", &[Condition(|cx| {
                !cx.model().contains("EOS") && (!cx.get("AFInfoCount").truthy() || cx.get("AFInfoCount") != 36)
            })]),
            info("Canon_AFInfo_0x000b", &[Condition(|cx| !cx.model().contains("EOS")), Unknown, Format("int16u[8]")]),
        ]),
        tag(0x000c, "PrimaryAFPoint", &[]),
    ],
    ..TableDef::new("Canon::AFInfo")
};

/// Newer AF information (MakerNotes tag 0x26 and 0x32)
pub static AF_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_serial_data),
    format: "int16u",
    tags: &[
        tag(0x0000, "AFInfoSize", &[Unknown]),
        tag(0x0001, "AFAreaMode", &[PrintMap(&[
            (0, "Off (Manual Focus)"),
            (1, "AF Point Expansion (surround)"),
            (2, "Single-point AF"),
            (4, "Auto"),
            (5, "Face Detect AF"),
            (6, "Face + Tracking"),
            (7, "Zone AF"),
            (8, "AF Point Expansion (4 point)"),
            (9, "Spot AF"),
            (10, "AF Point Expansion (8 point)"),
            (11, "Flexizone Multi (49 point)"),
            (12, "Flexizone Multi (9 point)"),
            (13, "Flexizone Single"),
            (14, "Large Zone AF"),
            (16, "Large Zone AF (vertical)"),
            (17, "Large Zone AF (horizontal)"),
            (19, "Flexible Zone AF 1"),
            (20, "Flexible Zone AF 2"),
            (21, "Flexible Zone AF 3"),
            (22, "Whole Area AF"),
        ])]),
        tag(0x0002, "NumAFPoints", &[RawConv(|v, cx| cx.keep("NumAFPoints", v))]),
        tag(0x0003, "ValidAFPoints", &[]),
        tag(0x0004, "CanonImageWidth", &[Group2("Image")]),
        tag(0x0005, "CanonImageHeight", &[Group2("Image")]),
        tag(0x0006, "AFImageWidth", &[]),
        tag(0x0007, "AFImageHeight", &[]),
        tag(0x0008, "AFAreaWidths", &[FormatOf("int16s", |cx| cx.val[2].clone())]),
        tag(0x0009, "AFAreaHeights", &[FormatOf("int16s", |cx| cx.val[2].clone())]),
        tag(0x000a, "AFAreaXPositions", &[FormatOf("int16s", |cx| cx.val[2].clone())]),
        tag(0x000b, "AFAreaYPositions", &[FormatOf("int16s", |cx| cx.val[2].clone())]),
        tag(0x000c, "AFPointsInFocus", &[
            FormatOf("int16s", |cx| int((&cx.val[2] + 15) / 16)),
            PrintConv(|v, _| bits(v, &[], 16)),
        ]),
        choice(id(0x000d), &[
            info("AFPointsSelected", &[
                Condition(|cx| cx.model().contains("EOS")),
                FormatOf("int16s", |cx| int((&cx.val[2] + 15) / 16)),
                PrintConv(|v, _| bits(v, &[], 16)),
            ]),
            info("Canon_AFInfo2_0x000d", &[Unknown, FormatOf("int16s", |cx| int((&cx.val[2] + 15) / 16) + 1)]),
        ]),
        tag(0x000e, "PrimaryAFPoint", &[Condition(|cx| !cx.model().contains("EOS") && !cx.get("AFInfo3").truthy())]),
    ],
    ..TableDef::new("Canon::AFInfo2")
};

/// AF micro-adjustment information (MakerNotes tag 0x4013)
pub static AF_MICRO_ADJ: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "AFMicroAdjMode", &[PrintMap(&[
            (0, "Disable"),
            (1, "Adjust all by the same amount"),
            (2, "Adjust by lens"),
        ])]),
        tag(2, "AFMicroAdjValue", &[Format("rational64s")]),
    ],
    ..TableDef::binary_rw("Canon::AFMicroAdj")
};

/// Most recent AF tracking record in the EOS R1, R5 Mark II, R6 Mark III and R8 Mark II CameraInfo (github488)
pub static AF_TRACKING_R5M2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(14, "AFFocusPosition", &[Format("int16s")]),
        tag(26, "AFSamplingRate", &[
            PrintConv(|v, _| if v.truthy() { cat![v, " Hz"] } else { "n/a".into() }),
            PrintConvInv(|v, _| if let Some(c) = re!(r"(\d+)").captures(v) { c[1].clone() } else { 0.into() }),
        ]),
        tag(88, "AFFocusDistance", &[
            Format("int16u"),
            PrintConv(|v, _| {
                if v.truthy() {
                    if v >= 65500 { "inf".into() } else { cat![v, " mm"] }
                } else {
                    "n/a".into()
                }
            }),
            PrintConvInv(|v, _| {
                if let Some(c) = re!(r"(\d+)").captures(v) {
                    c[1].clone()
                } else {
                    Value::from(if re!("(?i)inf").is_match(v) { 65526 } else { 0 })
                }
            }),
        ]),
        tag(139, "AFDetectedSubject", &[PrintMap(&[
            (0, "n/a"),
            (1, "None"),
            (2, "None"),
            (3, "None"),
            (4, "None"),
            (5, "Person"),
            (6, "Animal (cat)"),
            (7, "Animal (dog or bird)"),
            (8, "Animal (horse)"),
            (9, "Vehicle"),
        ])]),
        tag(143, "AFTrackingTarget", &[
            Mask(0xf),
            PrintMap(&[(0, "n/a"), (1, "None"), (2, "Head"), (3, "Body"), (4, "Face"), (5, "Eye")]),
        ]),
        tag(146, "AFDetectedParts", &[
            Format("int16u"),
            Mask(0x7c),
            PrintBits(&[(0, "Head"), (1, "Body"), (2, "Face"), (3, "Eye"), (4, "Both Eyes")]),
        ]),
        tag(148, "AFTrackingArea", &[Format("int16u[4]")]),
        tag(157, "AFEyeUsed", &[Mask(0x3), PrintMap(&[(0, "n/a"), (1, "Left"), (2, "Right"), (3, "Unresolved")])]),
    ],
    ..TableDef::binary_rw("Canon::AFTrackingR5m2")
};

/// Subject mode ambience information (MakerNotes tag 0x4020)
pub static AMBIENCE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[tag(1, "AmbienceSelection", &[PrintMap(&[
        (0, "Standard"),
        (1, "Vivid"),
        (2, "Warm"),
        (3, "Soft"),
        (4, "Cool"),
        (5, "Intense"),
        (6, "Brighter"),
        (7, "Darker"),
        (8, "Monochrome"),
    ])])],
    ..TableDef::binary_rw("Canon::Ambience")
};

/// Aspect ratio information (MakerNotes tag 0x9a)
pub static ASPECT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "AspectRatio", &[PrintMap(&[
            (0, "3:2"),
            (1, "1:1"),
            (2, "4:3"),
            (7, "16:9"),
            (8, "4:5"),
            (12, "3:2 (APS-H crop)"),
            (13, "3:2 (APS-C crop)"),
            (258, "4:3 crop"),
        ])]),
        tag(1, "CroppedImageWidth", &[]),
        tag(2, "CroppedImageHeight", &[]),
        tag(3, "CroppedImageLeft", &[]),
        tag(4, "CroppedImageTop", &[]),
    ],
    ..TableDef::binary_rw("Canon::AspectInfo")
};

/// Canon CCTP atoms.
pub static CCTP: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Video"],
    tags: &[],
    ..TableDef::new("Canon::CCTP")
};

/// 'CDI1' atom information.
pub static CDI1: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Image"],
    tags: &[key("IAD1", "IAD1", &[SubTable(&IAD1)])],
    ..TableDef::new("Canon::CDI1")
};

/// 'CMP1' atom information.
pub static CMP1: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Image"],
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(4, "CMP1Version", &[Format("int16u"), PrintConv(|v, _| sprintf!("%.4x", v))]),
        tag(8, "ImageWidth", &[Format("int32u")]),
        tag(12, "ImageHeight", &[Format("int32u")]),
        tag(16, "TileWidth", &[Format("int32u")]),
        tag(20, "TileHeight", &[Format("int32u")]),
        tag(24, "StoredBitDepth", &[]),
        tag(25, "NumPlanes", &[Mask(0xf0)]),
        tag(26, "EncodingType", &[Mask(0xf0), PrintMap(&[(0, "Raw/craw"), (3, "Raw from roll burst")])]),
        key("25.1", "CFALayout", &[Mask(0xf), PrintMap(&[(0, "RGGB"), (1, "GRBG"), (2, "GBRG"), (3, "BGGR")])]),
        key("26.1", "WaveletLevels", &[Mask(0xf)]),
    ],
    ..TableDef::binary("Canon::CMP1")
};

/// Canon CNOP atoms.
pub static CNOP: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Video"],
    tags: &[],
    ..TableDef::new("Canon::CNOP")
};

pub static CNTH: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Video"],
    write: Some(write_quicktime),
    writable: "1",
    more: &[("VARS", Data::Map(&[("ATOM_COUNT", Data::Int(1))]))],
    tags: &[key("CNDA", "ThumbnailImage", &[
        Group2("Preview"),
        Format("undef"),
        SetBase,
        RawConv(|v, cx| {
            cx.read_embedded(v);
            binary(v)
        }),
        RawConvInv(|v, _| v.clone()),
    ])],
    ..TableDef::new("Canon::CNTH")
};

/// Canon Timed MetaData.
pub static CTMD: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Image"],
    process: Some(process_ctmd),
    tags: &[
        tag(0x0001, "TimeStamp", &[
            Group2("Time"),
            RawConv(|v, _| {
                let fmt = if byte_order() == "MM" { "x2nCCCCCC" } else { "x2vCCCCCC" };
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d.%.2d", unpack(fmt, v))
            }),
            PrintConv(print_date),
        ]),
        tag(0x0004, "FocalInfo", &[SubTable(&FOCAL_INFO)]),
        tag(0x0005, "ExposureInfo", &[SubTable(&EXPOSURE_INFO)]),
        tag(0x0007, "ExifInfo7", &[SubTable(&EXIF_INFO)]),
        tag(0x0008, "ExifInfo8", &[SubTable(&EXIF_INFO)]),
        tag(0x0009, "ExifInfo9", &[SubTable(&EXIF_INFO)]),
        tag(0x000e, "LensCorrectionInfo", &[
            DataCondition(|cx| cx.data.len() == 328),
            SubTable(&LENS_CORRECTION_INFO),
        ]),
    ],
    ..TableDef::new("Canon::CTMD")
};

/// Flash models (github390)
pub static FLASH_MODEL: Names = &[
    (0, "n/a"),
    (4, "Speedlite 540EZ"),
    (5, "Speedlite 380EX"),
    (6, "Speedlite 550EX"),
    (8, "Speedlite ST-E2"),
    (9, "Speedlite MR-14EX"),
    (12, "Speedlite 580EX"),
    (13, "Speedlite 430EX"),
    (17, "Speedlite 580EX II"),
    (18, "Speedlite 430EX II"),
    (22, "Speedlite 600EX-RT"),
    (23, "Speedlite 600EX II-RT"),
    (24, "Speedlite 90EX"),
    (25, "Speedlite 430EX III-RT"),
    (31, "Speedlite EL-1 ver2"),
    (33, "Speedlite EL-5"),
    (34, "Speedlite EL-10"),
];

pub static CANON_WHITE_BALANCE: Names = &[
    (0, "Auto"),
    (1, "Daylight"),
    (2, "Cloudy"),
    (3, "Tungsten"),
    (4, "Fluorescent"),
    (5, "Flash"),
    (6, "Custom"),
    (7, "Black & White"),
    (8, "Shade"),
    (9, "Manual Temperature (Kelvin)"),
    (10, "PC Set1"),
    (11, "PC Set2"),
    (12, "PC Set3"),
    (14, "Daylight Fluorescent"),
    (15, "Custom 1"),
    (16, "Custom 2"),
    (17, "Underwater"),
    (18, "Custom 3"),
    (19, "Custom 4"),
    (20, "PC Set4"),
    (21, "PC Set5"),
    (23, "Auto (ambience priority)"),
];

/// Canon camera information for 1000D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_1000D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(615)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(19, "FlashModel", &[Mask(0x7f), PrintMap(FLASH_MODEL)]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(24, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(27, "MacroMagnification", &[
            Condition(|cx| cx.get("LensType").truthy() && cx.get("LensType") == 124),
            ValueConv(|v, _| exp((75 - v) * LN_2 * 3 / 40)),
            ValueConvInv(|v, _| if v > 0 { 75 - ln(v) / LN_2 * 40 / 3 } else { Undef }),
            PrintConv(|v, _| sprintf!("%.1fx", v)),
            PrintConvInv(|v, _| re!(r"\s*x").replace(v, "")),
        ]),
        tag(29, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(48, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(67, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(69, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(111, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(115, "ColorTemperature", &[Format("int16u")]),
        tag(226, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(228, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(230, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(267, "FirmwareVersion", &[Format("string[6]")]),
        tag(311, "DirectoryIndex", &[Group2("Image"), Format("int32u")]),
        tag(323, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(615, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
        tag(851, "TimeStamp", &[
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(2359, "LensModel", &[Format("string[64]")]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo1000D")
};

/// Picture styles used by the 5D (styles 0x4X may be downloaded from Canon) (called "ColorMatrix" in 1D owner manual)
pub static PICTURE_STYLES: Names = &[
    (0, "None"),
    (1, "Standard"),
    (2, "Portrait"),
    (3, "High Saturation"),
    (4, "Adobe RGB"),
    (5, "Low Saturation"),
    (6, "CM Set 1"),
    (7, "CM Set 2"),
    (0x21, "User Def. 1"),
    (0x22, "User Def. 2"),
    (0x23, "User Def. 3"),
    (0x41, "PC 1"),
    (0x42, "PC 2"),
    (0x43, "PC 3"),
    (0x81, "Standard"),
    (0x82, "Portrait"),
    (0x83, "Landscape"),
    (0x84, "Neutral"),
    (0x85, "Faithful"),
    (0x86, "Monochrome"),
    (0x87, "Auto"),
    (0x88, "Fine Detail"),
    (0xff, "n/a"),
    (0xffff, "n/a"),
];

/// .............................................................................. Camera information for 1D and 1DS
/// (MakerNotes tag 0x0d)
pub static CAMERA_INFO_1D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(10, "FocalLength", &[
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(13, "LensType", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConvInv(|v, _| int(v)),
            PrintLookup(&CANON_LENS_TYPES),
        ]),
        tag(14, "MinFocalLength", &[
            Format("int16u"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(16, "MaxFocalLength", &[
            Format("int16u"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(65, "SharpnessFrequency", &[
            Condition(|cx| re!(r"\b1D$").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (1, "Lowest"), (2, "Low"), (3, "Standard"), (4, "High"), (5, "Highest")]),
        ]),
        tag(66, "Sharpness", &[Condition(|cx| re!(r"\b1D$").is_match(cx.model())), Format("int8s")]),
        tag(68, "WhiteBalance", &[Condition(|cx| re!(r"\b1D$").is_match(cx.model())), PrintMap(CANON_WHITE_BALANCE)]),
        tag(71, "SharpnessFrequency", &[
            Condition(|cx| re!(r"\b1DS$").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (1, "Lowest"), (2, "Low"), (3, "Standard"), (4, "High"), (5, "Highest")]),
        ]),
        choice(id(72), &[
            info("ColorTemperature", &[Condition(|cx| re!(r"\b1D$").is_match(cx.model())), Format("int16u")]),
            info("Sharpness", &[Condition(|cx| re!(r"\b1DS$").is_match(cx.model())), Format("int8s")]),
        ]),
        tag(74, "WhiteBalance", &[
            Condition(|cx| re!(r"\b1DS$").is_match(cx.model())),
            PrintMap(CANON_WHITE_BALANCE),
        ]),
        tag(75, "PictureStyle", &[
            Condition(|cx| re!(r"\b1D$").is_match(cx.model())),
            PrintHex,
            PrintMap(PICTURE_STYLES),
        ]),
        tag(78, "ColorTemperature", &[Condition(|cx| re!(r"\b1DS$").is_match(cx.model())), Format("int16u")]),
        tag(81, "PictureStyle", &[
            Condition(|cx| re!(r"\b1DS$").is_match(cx.model())),
            PrintHex,
            PrintMap(PICTURE_STYLES),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo1D")
};

/// Camera information for 1D X (MakerNotes tag 0x0d)
pub static CAMERA_INFO_1DX: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0), id(27), id(142), id(427)],
    is_sub_dir: &[id(1012)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[(0x271, 1), (0x279, 2), (0x280, 3), (0x285, 4)])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "CameraTemperature", &[
            Format("int8u"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 3 {
                    cx.var_size -= 3;
                }
            }),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(35, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(125, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(140, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(142, "FocusDistanceLower", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 3 {
                    cx.var_size -= 4;
                }
                if cx.get("CanonFirm") == 4 {
                    cx.var_size += 5;
                }
            }),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(188, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(192, "ColorTemperature", &[Format("int16u")]),
        tag(244, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(423, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(425, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(427, "MaxFocalLength", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 2 {
                    cx.var_size += if cx.get("CanonFirm").truthy() { -8 } else { 0x10000 };
                }
            }),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(640, "FirmwareVersion", &[Format("string[6]"), NotWritable]),
        tag(720, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(732, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(1012, "PictureStyleInfo", &[Format("undef[246]"), SubTable(&PS_INFO2)]),
        tag(1476, "TimeStamp", &[
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo1DX")
};

pub static CANON_IMAGE_SIZE: Names = &[
    (-1, "n/a"),
    (0, "Large"),
    (1, "Medium"),
    (2, "Small"),
    (5, "Medium 1"),
    (6, "Medium 2"),
    (7, "Medium 3"),
    (8, "Postcard"),
    (9, "Widescreen"),
    (10, "Medium Widescreen"),
    (14, "Small 1"),
    (15, "Small 2"),
    (16, "Small 3"),
    (128, "640x480 Movie"),
    (129, "Medium Movie"),
    (130, "Small Movie"),
    (137, "1280x720 Movie"),
    (142, "1920x1080 Movie"),
    (143, "4096x2160 Movie"),
];

/// Camera information for 1DmkII and 1DSmkII (MakerNotes tag 0x0d)
pub static SATURATION: Lookup = Lookup {
    numbers: &[(0, "Normal")],
    other: Some(|v, inverse, _| print_parameter(v, inverse)),
    ..Lookup::EMPTY
};

/// Camera information for 1DmkII and 1DSmkII (MakerNotes tag 0x0d)
pub static CAMERA_INFO_1D_MK_II: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(9, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(12, "LensType", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConvInv(|v, _| int(v)),
            PrintLookup(&CANON_LENS_TYPES),
        ]),
        tag(17, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(19, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(45, "FocalType", &[PrintMap(&[(0, "Fixed"), (2, "Zoom")])]),
        tag(54, "WhiteBalance", &[PrintMap(CANON_WHITE_BALANCE)]),
        tag(55, "ColorTemperature", &[Format("int16uRev")]),
        tag(57, "CanonImageSize", &[Format("int16u"), PrintMap(CANON_IMAGE_SIZE)]),
        tag(102, "JPEGQuality", &[]),
        tag(108, "PictureStyle", &[PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(110, "Saturation", &[
            Format("int8s"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Normal")],
                other: Some(|v, inverse, _| print_parameter(v, inverse)),
                ..Lookup::EMPTY
            }),
        ]),
        tag(111, "ColorTone", &[Format("int8s"), PrintLookup(&SATURATION)]),
        tag(114, "Sharpness", &[Format("int8s")]),
        tag(115, "Contrast", &[Format("int8s"), PrintLookup(&SATURATION)]),
        tag(117, "ISO", &[Format("string[5]")]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo1DmkII")
};

/// Canon camera information for 1DmkIII and 1DSmkIII (MakerNotes tag 0x0d)
pub static CAMERA_INFO_1D_MK_III: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(682)],
    tags: &[
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(24, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(27, "MacroMagnification", &[
            Condition(|cx| cx.get("LensType").truthy() && cx.get("LensType") == 124),
            ValueConv(|v, _| exp((75 - v) * LN_2 * 3 / 40)),
            ValueConvInv(|v, _| if v > 0 { 75 - ln(v) / LN_2 * 40 / 3 } else { Undef }),
            PrintConv(|v, _| sprintf!("%.1fx", v)),
            PrintConvInv(|v, _| re!(r"\s*x").replace(v, "")),
        ]),
        tag(29, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(48, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(67, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(69, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(94, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(98, "ColorTemperature", &[Format("int16u")]),
        tag(134, "PictureStyle", &[PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(273, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(275, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(277, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(310, "FirmwareVersion", &[Format("string[6]")]),
        tag(370, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(374, "ShutterCount", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(382, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(682, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
        tag(1114, "TimeStamp1", &[
            Condition(|cx| re!(r"\b1D Mark III$").is_match(cx.model())),
            Group2("Time"),
            Format("int32u"),
            Shift("Time"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(1118, "TimeStamp", &[
            Group2("Time"),
            Format("int32u"),
            Shift("Time"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo1DmkIII")
};

/// Camera information for the 1DmkIIN (MakerNotes tag 0x0d)
pub static CAMERA_INFO_1D_MK_IIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(9, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(12, "LensType", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConvInv(|v, _| int(v)),
            PrintLookup(&CANON_LENS_TYPES),
        ]),
        tag(17, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(19, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(54, "WhiteBalance", &[PrintMap(CANON_WHITE_BALANCE)]),
        tag(55, "ColorTemperature", &[Format("int16uRev")]),
        tag(115, "PictureStyle", &[PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(116, "Sharpness", &[Format("int8s")]),
        tag(117, "Contrast", &[Format("int8s"), PrintLookup(&SATURATION)]),
        tag(118, "Saturation", &[Format("int8s"), PrintLookup(&SATURATION)]),
        tag(119, "ColorTone", &[Format("int8s"), PrintLookup(&SATURATION)]),
        tag(121, "ISO", &[Format("string[5]")]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo1DmkIIN")
};

pub static OFF_ON: Names = &[(0, "Off"), (1, "On")];

/// Canon camera information for 1DmkIV (MakerNotes tag 0x0d)
pub static CAMERA_INFO_1D_MK_IV: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0), id(86), id(339)],
    is_sub_dir: &[id(872)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[(0x1e8, 1), (0x1ed, 2)])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "HighlightTonePriority", &[PrintMap(OFF_ON)]),
        tag(8, "MeasuredEV2", &[
            Description("Measured EV 2"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 8 - 6),
            ValueConvInv(|v, _| int((v + 6) * 8 + 0.5)),
        ]),
        tag(9, "MeasuredEV3", &[
            Description("Measured EV 3"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 8 - 6),
            ValueConvInv(|v, _| int((v + 6) * 8 + 0.5)),
        ]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(25, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(30, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(53, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(84, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(86, "FocusDistanceLower", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 2 {
                    cx.var_size += if cx.get("CanonFirm").truthy() { -1 } else { 0x10000 };
                }
            }),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(120, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(124, "ColorTemperature", &[Format("int16u")]),
        tag(335, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(337, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(339, "MaxFocalLength", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 2 {
                    cx.var_size -= 4;
                }
            }),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(493, "FirmwareVersion", &[Format("string[6]"), NotWritable]),
        tag(556, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(568, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(872, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo1DmkIV")
};

/// Canon camera information for 40D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_40D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(603)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(24, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(27, "MacroMagnification", &[
            Condition(|cx| cx.get("LensType").truthy() && cx.get("LensType") == 124),
            ValueConv(|v, _| exp((75 - v) * LN_2 * 3 / 40)),
            ValueConvInv(|v, _| if v > 0 { 75 - ln(v) / LN_2 * 40 / 3 } else { Undef }),
            PrintConv(|v, _| sprintf!("%.1fx", v)),
            PrintConvInv(|v, _| re!(r"\s*x").replace(v, "")),
        ]),
        tag(29, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(48, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(67, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(69, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(111, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(115, "ColorTemperature", &[Format("int16u")]),
        tag(214, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(216, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(218, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(255, "FirmwareVersion", &[Format("string[6]")]),
        tag(307, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(319, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(603, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
        tag(839, "TimeStamp", &[
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(2347, "LensModel", &[Format("string[64]")]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo40D")
};

/// Canon camera information for 450D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_450D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(611)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(24, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(27, "MacroMagnification", &[
            Condition(|cx| cx.get("LensType").truthy() && cx.get("LensType") == 124),
            ValueConv(|v, _| exp((75 - v) * LN_2 * 3 / 40)),
            ValueConvInv(|v, _| if v > 0 { 75 - ln(v) / LN_2 * 40 / 3 } else { Undef }),
            PrintConv(|v, _| sprintf!("%.1fx", v)),
            PrintConvInv(|v, _| re!(r"\s*x").replace(v, "")),
        ]),
        tag(29, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(48, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(67, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(69, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(111, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(115, "ColorTemperature", &[Format("int16u")]),
        tag(222, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(263, "FirmwareVersion", &[Format("string[6]")]),
        tag(271, "OwnerName", &[Format("string[32]")]),
        tag(307, "DirectoryIndex", &[Group2("Image"), Format("int32u")]),
        tag(319, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(611, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
        tag(2355, "LensModel", &[Format("string[64]")]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo450D")
};

/// Canon camera information for 500D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_500D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(779)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "HighlightTonePriority", &[PrintMap(OFF_ON)]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(25, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(30, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(49, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(80, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(82, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(115, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(119, "ColorTemperature", &[Format("int16u")]),
        tag(171, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(188, "HighISONoiseReduction", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(190, "AutoLightingOptimizer", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(246, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(248, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(250, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(400, "FirmwareVersion", &[
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
        tag(467, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(479, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(779, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo500D")
};

/// Canon camera information for 50D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_50D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0), id(238)],
    is_sub_dir: &[id(727)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[(0x15a, 1), (0x15e, 2)])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "HighlightTonePriority", &[PrintMap(OFF_ON)]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(25, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(30, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(49, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(80, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(82, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(111, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(115, "ColorTemperature", &[Format("int16u")]),
        tag(167, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(189, "HighISONoiseReduction", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(191, "AutoLightingOptimizer", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(234, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(236, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(238, "MaxFocalLength", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 2 {
                    cx.var_size += if cx.get("CanonFirm").truthy() { -4 } else { 0x10000 };
                }
            }),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(350, "FirmwareVersion", &[Format("string[6]"), NotWritable]),
        tag(411, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(423, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(727, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo50D")
};

/// Canon camera information for 550D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_550D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(796)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "HighlightTonePriority", &[PrintMap(OFF_ON)]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(25, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(30, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(53, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(84, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(86, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(120, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(124, "ColorTemperature", &[Format("int16u")]),
        tag(176, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(255, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(257, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(259, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(420, "FirmwareVersion", &[
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
        tag(484, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(496, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(796, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo550D")
};

pub static USER_DEF_STYLES: Names = &[
    (0x41, "PC 1"),
    (0x42, "PC 2"),
    (0x43, "PC 3"),
    (0x81, "Standard"),
    (0x82, "Portrait"),
    (0x83, "Landscape"),
    (0x84, "Neutral"),
    (0x85, "Faithful"),
    (0x86, "Monochrome"),
    (0x87, "Auto"),
];

/// Camera information for 5D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_5D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8s",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(12, "LensType", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConvInv(|v, _| int(v)),
            PrintLookup(&CANON_LENS_TYPES),
        ]),
        tag(23, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(27, "MacroMagnification", &[
            Condition(|cx| cx.get("LensType").truthy() && cx.get("LensType") == 124),
            ValueConv(|v, _| exp((75 - v) * LN_2 * 3 / 40)),
            ValueConvInv(|v, _| if v > 0 { 75 - ln(v) / LN_2 * 40 / 3 } else { Undef }),
            PrintConv(|v, _| sprintf!("%.1fx", v)),
            PrintConvInv(|v, _| re!(r"\s*x").replace(v, "")),
        ]),
        tag(39, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(40, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(56, "AFPointsInFocus5D", &[
            Format("int16uRev"),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[
                    (0, "Center"),
                    (1, "Top"),
                    (2, "Bottom"),
                    (3, "Upper-left"),
                    (4, "Upper-right"),
                    (5, "Lower-left"),
                    (6, "Lower-right"),
                    (7, "Left"),
                    (8, "Right"),
                    (9, "AI Servo1"),
                    (10, "AI Servo2"),
                    (11, "AI Servo3"),
                    (12, "AI Servo4"),
                    (13, "AI Servo5"),
                    (14, "AI Servo6"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(84, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(88, "ColorTemperature", &[Format("int16u")]),
        tag(108, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(147, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(149, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(151, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(164, "FirmwareRevision", &[Format("string[8]")]),
        tag(172, "ShortOwnerName", &[Format("string[16]")]),
        tag(204, "DirectoryIndex", &[Group2("Image"), Format("int32u")]),
        tag(208, "FileIndex", &[
            Group2("Image"),
            Format("int16u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(232, "ContrastStandard", &[]),
        tag(233, "ContrastPortrait", &[]),
        tag(234, "ContrastLandscape", &[]),
        tag(235, "ContrastNeutral", &[]),
        tag(236, "ContrastFaithful", &[]),
        tag(237, "ContrastMonochrome", &[]),
        tag(238, "ContrastUserDef1", &[]),
        tag(239, "ContrastUserDef2", &[]),
        tag(240, "ContrastUserDef3", &[]),
        tag(241, "SharpnessStandard", &[]),
        tag(242, "SharpnessPortrait", &[]),
        tag(243, "SharpnessLandscape", &[]),
        tag(244, "SharpnessNeutral", &[]),
        tag(245, "SharpnessFaithful", &[]),
        tag(246, "SharpnessMonochrome", &[]),
        tag(247, "SharpnessUserDef1", &[]),
        tag(248, "SharpnessUserDef2", &[]),
        tag(249, "SharpnessUserDef3", &[]),
        tag(250, "SaturationStandard", &[]),
        tag(251, "SaturationPortrait", &[]),
        tag(252, "SaturationLandscape", &[]),
        tag(253, "SaturationNeutral", &[]),
        tag(254, "SaturationFaithful", &[]),
        tag(255, "FilterEffectMonochrome", &[PrintMap(&[
            (-559038737, "n/a"),
            (0, "None"),
            (1, "Yellow"),
            (2, "Orange"),
            (3, "Red"),
            (4, "Green"),
        ])]),
        tag(256, "SaturationUserDef1", &[]),
        tag(257, "SaturationUserDef2", &[]),
        tag(258, "SaturationUserDef3", &[]),
        tag(259, "ColorToneStandard", &[]),
        tag(260, "ColorTonePortrait", &[]),
        tag(261, "ColorToneLandscape", &[]),
        tag(262, "ColorToneNeutral", &[]),
        tag(263, "ColorToneFaithful", &[]),
        tag(264, "ToningEffectMonochrome", &[PrintMap(&[
            (-559038737, "n/a"),
            (0, "None"),
            (1, "Sepia"),
            (2, "Blue"),
            (3, "Purple"),
            (4, "Green"),
        ])]),
        tag(265, "ColorToneUserDef1", &[]),
        tag(266, "ColorToneUserDef2", &[]),
        tag(267, "ColorToneUserDef3", &[]),
        tag(268, "UserDef1PictureStyle", &[Format("int16u"), PrintHex, PrintMap(USER_DEF_STYLES)]),
        tag(270, "UserDef2PictureStyle", &[Format("int16u"), PrintMap(USER_DEF_STYLES)]),
        tag(272, "UserDef3PictureStyle", &[Format("int16u"), PrintMap(USER_DEF_STYLES)]),
        tag(284, "TimeStamp", &[
            Group2("Time"),
            Format("int32u"),
            Shift("Time"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo5D")
};

pub static ON_OFF: Names = &[(0, "On"), (1, "Off")];

/// Camera information for 5D Mark II (MakerNotes tag 0x0d)
pub static CAMERA_INFO_5D_MK_II: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0), id(234)],
    is_sub_dir: &[id(759)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[(0x15a, 1), (0x17e, 2)])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "HighlightTonePriority", &[PrintMap(OFF_ON)]),
        tag(19, "FlashModel", &[Mask(0x7f), PrintMap(FLASH_MODEL)]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(25, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(27, "MacroMagnification", &[
            Condition(|cx| cx.get("LensType").truthy() && cx.get("LensType") == 124),
            ValueConv(|v, _| exp((75 - v) * LN_2 * 3 / 40)),
            ValueConvInv(|v, _| if v > 0 { 75 - ln(v) / LN_2 * 40 / 3 } else { Undef }),
            PrintConv(|v, _| sprintf!("%.1fx", v)),
            PrintConvInv(|v, _| re!(r"\s*x").replace(v, "")),
        ]),
        tag(30, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(49, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(80, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(82, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(91, "MeteringMode", &[PrintMap(&[
            (1, "Spot"),
            (3, "Evaluative"),
            (4, "Partial"),
            (5, "Center-weighted average"),
        ])]),
        tag(95, "DriveMode2", &[PrintMap(&[
            (0, "Single"),
            (1, "Continuous"),
            (16, "Self-timer: 10 s"),
            (17, "Self-timer: 2 s"),
        ])]),
        tag(99, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(103, "FlashExposureComp", &[
            Description("Flash Exposure Compensation"),
            ValueConv(|v, _| canon_ev(&(v * 4))),
            ValueConvInv(|v, _| int(canon_ev_inv(v) / 4 + 0.5)),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(111, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(115, "ColorTemperature", &[Format("int16u")]),
        tag(167, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(180, "ExposureLevelIncrements", &[PrintMap(&[(0, "1/3 stop"), (1, "1 stop")])]),
        tag(181, "SpeedIncrements", &[PrintMap(&[(0, "1/3 stop"), (1, "1 stop")])]),
        tag(182, "ISOExpansion", &[PrintMap(OFF_ON)]),
        tag(183, "AEBAutoCancel", &[PrintMap(ON_OFF)]),
        tag(184, "AEBSequence", &[PrintMap(&[(0, "0,-,+"), (1, "-,0,+")])]),
        tag(185, "SafetyShift", &[PrintMap(&[(0, "Disabled"), (1, "Enabled")])]),
        tag(186, "FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/200-1/60 Auto"), (2, "1/200 Fixed")])]),
        tag(188, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "On")])]),
        tag(189, "HighISONoiseReduction", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(190, "HighlightTonePriority", &[PrintMap(&[(0, "Disable"), (1, "Enable")])]),
        tag(191, "AutoLightingOptimizer", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(196, "LensDriveNoAF", &[PrintMap(&[(0, "Focus Search On"), (1, "Focus Search Off")])]),
        tag(197, "LensAFStopButton", &[PrintMap(&[
            (0, "AF Stop"),
            (1, "AF Start"),
            (2, "AE Lock"),
            (3, "AF Point: M->Auto/Auto->ctr"),
            (4, "One Shot <-> AI Servo"),
            (5, "IS Start"),
        ])]),
        tag(198, "AFPointSelectionMethod", &[PrintMap(&[
            (0, "Normal"),
            (1, "Multi-controller Direct"),
            (2, "Quick Control Dial Direct"),
        ])]),
        tag(199, "SuperimposedDisplay", &[PrintMap(ON_OFF)]),
        tag(200, "AFAssistBeam", &[PrintMap(ON_OFF)]),
        tag(201, "MirrorLockup", &[PrintMap(&[(0, "Disable"), (1, "Enable")])]),
        tag(202, "AFPointAreaExpansion", &[PrintMap(&[(0, "Disable"), (1, "Enable")])]),
        tag(203, "AFMicroAdjMode", &[PrintMap(&[
            (0, "Disable"),
            (1, "Adjust all by the same amount"),
            (2, "Adjust by lens"),
        ])]),
        tag(207, "AFMicroAdjByLensValue", &[
            ValueConv(|v, _| if v < 128 { v.clone() } else { v - 256 }),
            ValueConvInv(|v, _| if v >= 0 { v.clone() } else { v + 256 }),
        ]),
        tag(209, "AFMicroAdjAllValue", &[
            ValueConv(|v, _| if v < 128 { v.clone() } else { v - 256 }),
            ValueConvInv(|v, _| if v >= 0 { v.clone() } else { v + 256 }),
        ]),
        tag(212, "ShutterButtonAFOn", &[PrintMap(&[
            (0, "Metering + AF start"),
            (1, "Metering + AF start/AF stop"),
            (2, "Metering start/Meter + AF start"),
            (3, "AD lock/Metering + AF start"),
            (4, "Metering + AF start/disable"),
        ])]),
        tag(213, "AFOnAELockButtonSwitch", &[PrintMap(&[(0, "Disable"), (1, "Enable")])]),
        tag(214, "SetButtonWhenShooting", &[PrintMap(&[
            (0, "Normal (disabled)"),
            (1, "Image Quality"),
            (2, "Picture Style"),
            (3, "Menu Display"),
            (4, "Image Playback"),
            (5, "Quick Control Screen"),
            (6, "Record Movie (Live View)"),
        ])]),
        tag(215, "DialDirectionTvAv", &[PrintMap(&[(0, "Normal"), (1, "Reversed")])]),
        tag(216, "FocusingScreen", &[PrintMap(&[(0, "Eg-A"), (1, "Eg-D"), (2, "Eg-S")])]),
        tag(217, "AddOriginalDescisionData", &[PrintMap(OFF_ON)]),
        tag(230, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(232, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(234, "MaxFocalLength", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 2 {
                    cx.var_size += if cx.get("CanonFirm").truthy() { -36 } else { 0x10000 };
                }
            }),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(382, "FirmwareVersion", &[
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
        tag(398, "OwnerName", &[Priority(0), Format("string[32]")]),
        tag(443, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(455, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(747, "PeripheralIlluminationCorr", &[PrintMap(&[(0, "Enable"), (1, "Disable")])]),
        tag(755, "ColorSpace", &[PrintMap(&[(1, "sRGB"), (2, "Adobe RGB")])]),
        tag(759, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
        tag(1195, "TimeStamp", &[
            Condition(|cx| cx.get("CanonFirmVer").truthy() && cx.get("CanonFirmVer").starts_with("1.")),
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(1199, "TimeStamp", &[
            Condition(|cx| cx.get("CanonFirmVer").truthy() && cx.get("CanonFirmVer").starts_with("2.")),
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo5DmkII")
};

/// Camera information for 5D Mark III (MakerNotes tag 0x0d)
pub static CAMERA_INFO_5D_MK_III: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0), id(27), id(35), id(142), id(343)],
    is_sub_dir: &[id(944)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[(0x22c, 1), (0x22d, 2), (0x23c, 3), (0x242, 4), (0x247, 5)])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "CameraTemperature", &[
            Format("int8u"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 3 {
                    cx.var_size += if cx.get("CanonFirm").truthy() { -1 } else { 0x10000 };
                }
            }),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(35, "FocalLength", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") == 1 {
                    cx.var_size -= 3;
                }
                if cx.get("CanonFirm") == 2 {
                    cx.var_size -= 2;
                }
                if cx.get("CanonFirm") >= 4 {
                    cx.var_size += 6;
                }
            }),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(125, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(140, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(142, "FocusDistanceLower", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 3 {
                    cx.var_size -= 4;
                }
                if cx.get("CanonFirm") > 4 {
                    cx.var_size += 5;
                }
            }),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(188, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(192, "ColorTemperature", &[Format("int16u")]),
        tag(244, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(339, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(341, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(343, "MaxFocalLength", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 3 {
                    cx.var_size -= 8;
                }
            }),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(356, "LensSerialNumber", &[
            Priority(0),
            Format("undef[5]"),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(lens_serial_number_value_inv),
        ]),
        tag(572, "FirmwareVersion", &[Format("string[6]"), NotWritable]),
        tag(652, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(656, "FileIndex2", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(664, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(668, "DirectoryIndex2", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(944, "PictureStyleInfo", &[Format("undef[246]"), SubTable(&PS_INFO2)]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo5DmkIII")
};

/// Canon camera information for 600D and 1100D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_600D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(763)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "HighlightTonePriority", &[PrintMap(OFF_ON)]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(25, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(30, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(56, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(87, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(89, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(123, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(127, "ColorTemperature", &[Format("int16u")]),
        tag(179, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(234, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(236, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(238, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(411, "FirmwareVersion", &[
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
        tag(475, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(487, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(763, "PictureStyleInfo", &[Format("undef[246]"), SubTable(&PS_INFO2)]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo600D")
};

/// Canon camera information for 60D/1200D (MakerNotes tag 0x0d) NOTE: Can probably borrow more 50D tags here,
/// possibly with an offset.
pub static CAMERA_INFO_60D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(761), id(801)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(25, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(30, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(54, "CameraOrientation", &[
            Condition(|cx| re!("EOS 60D$").is_match(cx.model())),
            PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 90 CW"), (2, "Rotate 270 CW")]),
        ]),
        tag(58, "CameraOrientation", &[
            Condition(|cx| re!(r"\b(1200D|REBEL T5|Kiss X70)\b").is_match(cx.model())),
            PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 90 CW"), (2, "Rotate 270 CW")]),
        ]),
        tag(85, "FocusDistanceUpper", &[
            Condition(|cx| re!("EOS 60D$").is_match(cx.model())),
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(87, "FocusDistanceLower", &[
            Condition(|cx| re!("EOS 60D$").is_match(cx.model())),
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(125, "ColorTemperature", &[Condition(|cx| re!("EOS 60D$").is_match(cx.model())), Format("int16u")]),
        tag(232, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(234, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(236, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(409, "FirmwareVersion", &[Format("string[6]"), NotWritable]),
        tag(473, "FileIndex", &[
            Condition(|cx| re!("EOS 60D$").is_match(cx.model())),
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(485, "DirectoryIndex", &[
            Condition(|cx| re!("EOS 60D$").is_match(cx.model())),
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(761, "PictureStyleInfo", &[
            Condition(|cx| re!(r"\b(1200D|REBEL T5|Kiss X70)\b").is_match(cx.model())),
            SubTable(&PS_INFO2),
        ]),
        tag(801, "PictureStyleInfo", &[Condition(|cx| re!("EOS 60D$").is_match(cx.model())), SubTable(&PS_INFO2)]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo60D")
};

/// Canon camera information for 650D/700D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_650D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(912)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(35, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(125, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(140, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(142, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(188, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(192, "ColorTemperature", &[Format("int16u")]),
        tag(244, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(295, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(297, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(299, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(539, "FirmwareVersion", &[
            Condition(|cx| re!(r"(650D|REBEL T4i|Kiss X6i)\b").is_match(cx.model())),
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
        tag(544, "FirmwareVersion", &[
            Condition(|cx| re!(r"(700D|REBEL T5i|Kiss X7i)\b").is_match(cx.model())),
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
        tag(624, "FileIndex", &[
            Condition(|cx| re!(r"(650D|REBEL T4i|Kiss X6i)\b").is_match(cx.model())),
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(628, "FileIndex", &[
            Condition(|cx| re!(r"(700D|REBEL T5i|Kiss X7i)\b").is_match(cx.model())),
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(636, "DirectoryIndex", &[
            Condition(|cx| re!(r"(650D|REBEL T4i|Kiss X6i)\b").is_match(cx.model())),
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(640, "DirectoryIndex", &[
            Condition(|cx| re!(r"(700D|REBEL T5i|Kiss X7i)\b").is_match(cx.model())),
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(912, "PictureStyleInfo", &[Format("undef[246]"), SubTable(&PS_INFO2)]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo650D")
};

/// Camera information for 6D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_6D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(966)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(35, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(131, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(146, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(148, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(194, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(198, "ColorTemperature", &[Format("int16u")]),
        tag(250, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(353, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(355, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(357, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(598, "FirmwareVersion", &[Format("string[6]"), NotWritable]),
        tag(682, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(694, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(966, "PictureStyleInfo", &[Format("undef[246]"), SubTable(&PS_INFO2)]),
        tag(1430, "TimeStamp", &[
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo6D")
};

/// Canon camera information for 70D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_70D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(975)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(35, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(132, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(147, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(149, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(199, "ColorTemperature", &[Format("int16u")]),
        tag(358, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(360, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(362, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(606, "FirmwareVersion", &[Format("string[6]"), NotWritable]),
        tag(691, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(703, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(975, "PictureStyleInfo", &[Format("undef[246]"), SubTable(&PS_INFO2)]),
        tag(1439, "TimeStamp", &[
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo70D")
};

/// Canon camera information for 750D/760D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_750D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(35, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(150, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(165, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(167, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(305, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(309, "ColorTemperature", &[Format("int16u")]),
        tag(361, "PictureStyle", &[Format("int8u"), PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(388, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(390, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(392, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(1085, "FirmwareVersion", &[
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
        tag(1097, "FirmwareVersion", &[
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo750D")
};

/// Camera information for 7D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_7D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0), id(30)],
    is_sub_dir: &[id(807)],
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[(0x1a8, 1), (0x1ac, 2)])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "HighlightTonePriority", &[PrintMap(OFF_ON)]),
        tag(8, "MeasuredEV2", &[
            Description("Measured EV 2"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 8 - 6),
            ValueConvInv(|v, _| int((v + 6) * 8 + 0.5)),
        ]),
        tag(9, "MeasuredEV", &[
            Description("Measured EV"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 8 - 6),
            ValueConvInv(|v, _| int((v + 6) * 8 + 0.5)),
        ]),
        tag(21, "FlashMeteringMode", &[PrintMap(&[
            (0, "E-TTL"),
            (3, "TTL"),
            (4, "External Auto"),
            (5, "External Manual"),
            (6, "Off"),
        ])]),
        tag(25, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(30, "FocalLength", &[
            Format("int16uRev"),
            Hook(|cx| {
                if cx.get("CanonFirm") < 2 {
                    cx.var_size += if cx.get("CanonFirm").truthy() { -4 } else { 0x10000 };
                }
            }),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(53, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(84, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(86, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(119, "WhiteBalance", &[Format("int16u"), PrintMap(CANON_WHITE_BALANCE)]),
        tag(123, "ColorTemperature", &[Format("int16u")]),
        tag(175, "CameraPictureStyle", &[
            PrintHex,
            PrintMap(&[
                (0x21, "User Defined 1"),
                (0x22, "User Defined 2"),
                (0x23, "User Defined 3"),
                (0x81, "Standard"),
                (0x82, "Portrait"),
                (0x83, "Landscape"),
                (0x84, "Neutral"),
                (0x85, "Faithful"),
                (0x86, "Monochrome"),
            ]),
        ]),
        tag(201, "HighISONoiseReduction", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(274, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(276, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(278, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(428, "FirmwareVersion", &[
            Format("string[6]"),
            NotWritable,
            RawConv(|v, _| when(re!(r"^\d+\.\d+\.\d+\s*$").is_match(v), v)),
        ]),
        tag(444, "OwnerName", &[Priority(0), Format("string[32]")]),
        tag(491, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(503, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
        tag(807, "PictureStyleInfo", &[Format("undef[222]"), SubTable(&PS_INFO)]),
        tag(1247, "TimeStamp", &[
            Condition(|cx| cx.get("CanonFirmVer").truthy() && cx.get("CanonFirmVer").starts_with("1.")),
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(1251, "TimeStamp", &[
            Condition(|cx| cx.get("CanonFirmVer").truthy() && cx.get("CanonFirmVer").starts_with("2.")),
            Group2("Time"),
            Format("int16u[3]"),
            Shift("Time"),
            RawConv(time_stamp_raw),
            ValueConv(time_stamp_value),
            ValueConvInv(time_stamp_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo7D")
};

/// Canon camera information for 80D (MakerNotes tag 0x0d)
pub static CAMERA_INFO_80D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(3, "FNumber", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp((v - 8) / 16 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 8),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "ExposureTime", &[
            Group2("Image"),
            Format("int8u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(4.0 * LN_2 * (1 - canon_ev(&(v - 24))))),
            ValueConvInv(|v, _| canon_ev_inv(&(1 - ln(v) / (4.0 * LN_2))) + 24),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ISO", &[
            Group2("Image"),
            Format("int8u"),
            ValueConv(|v, _| 100 * exp((v / 8 - 9) * LN_2)),
            ValueConvInv(|v, _| (ln(v / 100) / LN_2 + 9) * 8),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "CameraTemperature", &[
            Format("int8u"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(35, "FocalLength", &[
            Format("int16uRev"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(150, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 90 CW"),
            (2, "Rotate 270 CW"),
        ])]),
        tag(165, "FocusDistanceUpper", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(167, "FocusDistanceLower", &[
            Format("int16uRev"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(314, "ColorTemperature", &[Format("int16u")]),
        tag(393, "LensType", &[Format("int16uRev"), ValueConvInv(|v, _| int(v)), PrintLookup(&CANON_LENS_TYPES)]),
        tag(395, "MinFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(397, "MaxFocalLength", &[
            Format("int16uRev"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(1114, "FirmwareVersion", &[Format("string[6]"), NotWritable]),
        tag(1198, "FileIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
        tag(1210, "DirectoryIndex", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v - 1),
            ValueConvInv(|v, _| v + 1),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfo80D")
};

pub static CAMERA_INFO_G5XII: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(659, "ShutterCount", &[Condition(|cx| cx.get("FileType") == "JPEG"), Format("int32u")]),
        tag(2709, "ShutterCount", &[Condition(|cx| cx.get("FileType") == "CR3"), Format("int32u")]),
        tag(2849, "DirectoryIndex", &[
            Condition(|cx| cx.get("FileType") == "JPEG"),
            Group2("Image"),
            Format("int32u"),
        ]),
        tag(2861, "FileIndex", &[
            Condition(|cx| cx.get("FileType") == "JPEG"),
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoG5XII")
};

/// Canon camera information for PowerShot models (MakerNotes tag 0x0d)
pub static CAMERA_INFO_POWERSHOT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "ISO", &[
            Group2("Image"),
            ValueConv(|v, _| 100 * exp((v - 411) / 96 * LN_2)),
            ValueConvInv(|v, _| ln(v / 100) / LN_2 * 96 + 411),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(5, "FNumber", &[
            Group2("Image"),
            ValueConv(|v, _| exp(v / 192 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 192 / LN_2),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(6, "ExposureTime", &[
            Group2("Image"),
            ValueConv(|v, _| exp(-v / 96 * LN_2)),
            ValueConvInv(|v, _| -ln(v) * 96 / LN_2),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(23, "Rotation", &[]),
        tag(135, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 138),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(145, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 148),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoPowerShot")
};

/// Canon camera information for some PowerShot models (MakerNotes tag 0x0d)
pub static CAMERA_INFO_POWERSHOT2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(1, "ISO", &[
            Group2("Image"),
            ValueConv(|v, _| 100 * exp((v - 411) / 96 * LN_2)),
            ValueConvInv(|v, _| ln(v / 100) / LN_2 * 96 + 411),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(6, "FNumber", &[
            Group2("Image"),
            ValueConv(|v, _| exp(v / 192 * LN_2)),
            ValueConvInv(|v, _| ln(v) * 192 / LN_2),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "ExposureTime", &[
            Group2("Image"),
            ValueConv(|v, _| exp(-v / 96 * LN_2)),
            ValueConvInv(|v, _| -ln(v) * 96 / LN_2),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(24, "Rotation", &[]),
        tag(153, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 156),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(159, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 162),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(164, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 167),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(168, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 171),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(261, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 264),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoPowerShot2")
};

pub static CAMERA_INFO_R100: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[tag(2767, "ShutterCount", &[
        Format("int32u"),
        RawConv(|v, _| unless(v == 0 || v == 65535 || v == 0xffffffff, v)),
    ])],
    ..TableDef::binary_rw("Canon::CameraInfoR100")
};

pub static CAMERA_INFO_R3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(36, "AFTrackingHistory", &[
            DataCondition(|cx| re!(r"^[\x05\x0d]").is_match(cx.data)),
            Format("undef[2048]"),
            NotWritable,
            ValueConv(|v, _| tracking_history_128(&v.to_str(), 0)),
        ]),
        tag(4009, "ShutterCount", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0 || v == 65535 || v == 0xffffffff, v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoR3")
};

pub static CAMERA_INFO_R50V: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[tag(2123, "PowerOnTime", &[
        Group2("Time"),
        Format("int32u"),
        Shift("Time"),
        RawConv(|v, _| when(v.truthy(), v)),
        ValueConv(|v, _| unix_time(v, false)),
        ValueConvInv(|v, _| get_unix_time(v, false)),
        PrintConv(print_date),
        PrintConvInv(|v, cx| cx.inverse_date(v)),
    ])],
    ..TableDef::binary_rw("Canon::CameraInfoR50V")
};

pub static CAMERA_INFO_R5M2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(2)],
    tags: &[
        tag(2, "AFTrackingInfo", &[
            DataCondition(|cx| {
                re!(r"^\x15[\x00\x01]").is_match(cx.data) && cx.data.substr(0x57, 1) == "\0" && cx.data.substr(0x78, 1) == "\0"
            }),
            Format("undef[168]"),
            SubTable(&AF_TRACKING_R5M2),
        ]),
        tag(2123, "PowerOnTime", &[
            Group2("Time"),
            Format("int32u"),
            Shift("Time"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(2145, "FormatFileNumber", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(2149, "PowerOnFileNumber", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(2151, "PowerOnDirectoryNumber", &[Format("int16u")]),
        tag(2153, "WakeFileNumber", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(3952, "BurstShotNumber", &[Format("undef[4]"), ValueConv(|v, _| unpack1("N", v))]),
        tag(4386, "ImageStabilizationMode", &[
            Format("int8s"),
            PrintMap(&[(-1, "n/a"), (0, "Mode 1"), (1, "Mode 2"), (2, "Mode 3")]),
        ]),
        key("2.1", "AFTrackingHistory", &[
            DataCondition(|cx| {
                re!(r"^\x15[\x00\x01]").is_match(cx.data) && cx.data.substr(0x57, 1) == "\0" && cx.data.substr(0x78, 1) == "\0"
            }),
            Format("undef[2016]"),
            NotWritable,
            ValueConv(|v, _| tracking_history(&v.to_str())),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoR5m2")
};

pub static CAMERA_INFO_R6: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(36, "AFTrackingHistory", &[
            Format("undef[2048]"),
            NotWritable,
            ValueConv(|v, _| tracking_history_128(&v.to_str(), 1)),
        ]),
        tag(2522, "CameraTemperature", &[
            Group2("Camera"),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(2801, "ShutterCount", &[Format("int32u")]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoR6")
};

pub static CAMERA_INFO_R6M2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(36, "AFTrackingHistory", &[
            DataCondition(|cx| re!(r"^[\x05\x0d]").is_match(cx.data)),
            Format("undef[2048]"),
            NotWritable,
            ValueConv(|v, _| tracking_history_128(&v.to_str(), 0)),
        ]),
        tag(3369, "ShutterCount", &[Format("int32u")]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoR6m2")
};

pub static CAMERA_INFO_R6M3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(2)],
    tags: &[
        tag(2, "AFTrackingInfo", &[
            DataCondition(|cx| {
                re!(r"^\x15[\x00\x01]").is_match(cx.data) && cx.data.substr(0x57, 1) == "\0" && cx.data.substr(0x78, 1) == "\0"
            }),
            Format("undef[168]"),
            SubTable(&AF_TRACKING_R5M2),
        ]),
        tag(2123, "PowerOnTime", &[
            Group2("Time"),
            Format("int32u"),
            Shift("Time"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(2157, "ImageCount", &[Format("int16u")]),
        key("2.1", "AFTrackingHistory", &[
            DataCondition(|cx| {
                re!(r"^\x15[\x00\x01]").is_match(cx.data) && cx.data.substr(0x57, 1) == "\0" && cx.data.substr(0x78, 1) == "\0"
            }),
            Format("undef[2016]"),
            NotWritable,
            ValueConv(|v, _| tracking_history(&v.to_str())),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoR6m3")
};

pub static CAMERA_INFO_R7: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(36, "AFTrackingHistory", &[
            StartsWith(b"\x07"),
            Format("undef[2048]"),
            NotWritable,
            ValueConv(|v, _| tracking_history_128(&v.to_str(), 2)),
        ]),
        tag(3219, "ShutterCount", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0 || v == 65535 || v == 0xffffffff, v)),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoR7")
};

pub static CAMERA_INFO_RP: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(2396, "ShutterCount", &[
            Condition(|cx| cx.get("CanonFirmVer").truthy() && cx.get("CanonFirmVer") == "1.0.1"),
            Format("int32u"),
        ]),
        tag(2400, "ShutterCount", &[
            Condition(|cx| cx.get("CanonFirmVer").truthy() && text_ge(cx.get("CanonFirmVer"), "1.6.0")),
            Format("int32u"),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoRP")
};

/// Unknown Canon camera information (MakerNotes tag 0x0d)
pub static CAMERA_INFO_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8s",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "FirmwareInfo", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            NotWritable,
            LookAhead,
            RawConv(|v, cx| find_firm_ver(cx, v, &[])),
        ]),
        tag(363, "LensSerialNumber", &[
            Condition(|cx| cx.model().starts_with("Canon EOS 5DS")),
            Priority(0),
            Format("undef[5]"),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(lens_serial_number_value_inv),
        ]),
        tag(1473, "FirmwareVersion", &[
            DataCondition(|cx| re!(r"^\d\.\d\.\d\x00").is_match(cx.data)),
            Format("string[6]"),
            NotWritable,
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoUnknown")
};

/// Unknown Canon camera information (MakerNotes tag 0x0d)
pub static CAMERA_INFO_UNKNOWN16: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[],
    ..TableDef::binary_rw("Canon::CameraInfoUnknown16")
};

/// Unknown Canon camera information (MakerNotes tag 0x0d)
pub static CAMERA_INFO_UNKNOWN32: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(-3, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") > 400),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(71, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 72),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(83, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 85),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(91, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 93 || cx.get("CameraInfoCount") == 94),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(92, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 96),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(100, "CameraTemperature", &[
            Condition(|cx| cx.get("CameraInfoCount") == 104),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraInfoUnknown32")
};

pub static CANON_QUALITY: Names = &[
    (-1, "n/a"),
    (1, "Economy"),
    (2, "Normal"),
    (3, "Fine"),
    (4, "RAW"),
    (5, "Superfine"),
    (7, "CRAW"),
    (130, "Light (RAW)"),
    (131, "Standard (RAW)"),
];

/// .............................................................................. Canon camera settings (MakerNotes
/// tag 0x01) BinaryData (keys are indices into the int16s array)
pub static CAMERA_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    data_members: &[id(22), id(25)],
    tags: &[
        tag(1, "MacroMode", &[PrintMap(&[(1, "Macro"), (2, "Normal")])]),
        tag(2, "SelfTimer", &[
            PrintConv(|v, _| {
                if !v.truthy() {
                    return "Off".into();
                }
                cat![(v & 0xfff) / 10, " s", if (v & 0x4000).truthy() { ", Custom" } else { "" }]
            }),
            PrintConvInv(|v, _| {
                if re!("(?i)^Off").is_match(v) {
                    return 0.into();
                }
                let v = re!(r"(?i)\s*s(ec)?\b").replace(v, "");
                if let Some(v) = re!(r"(?i),?\s*Custom$").changed(&v, "") { (v * 10) | 0x4000 } else { v * 10 }
            }),
        ]),
        tag(3, "Quality", &[PrintMap(CANON_QUALITY)]),
        tag(4, "CanonFlashMode", &[PrintMap(&[
            (-1, "n/a"),
            (0, "Off"),
            (1, "Auto"),
            (2, "On"),
            (3, "Red-eye reduction"),
            (4, "Slow-sync"),
            (5, "Red-eye reduction (Auto)"),
            (6, "Red-eye reduction (On)"),
            (16, "External flash"),
        ])]),
        tag(5, "ContinuousDrive", &[PrintMap(&[
            (0, "Single"),
            (1, "Continuous"),
            (2, "Movie"),
            (3, "Continuous, Speed Priority"),
            (4, "Continuous, Low"),
            (5, "Continuous, High"),
            (6, "Silent Single"),
            (8, "Continuous, High+"),
            (9, "Single, Silent"),
            (10, "Continuous, Silent"),
        ])]),
        tag(7, "FocusMode", &[PrintMap(&[
            (0, "One-shot AF"),
            (1, "AI Servo AF"),
            (2, "AI Focus AF"),
            (3, "Manual Focus (3)"),
            (4, "Single"),
            (5, "Continuous"),
            (6, "Manual Focus (6)"),
            (16, "Pan Focus"),
            (256, "One-shot AF (Live View)"),
            (257, "AI Servo AF (Live View)"),
            (258, "AI Focus AF (Live View)"),
            (512, "Movie Snap Focus"),
            (519, "Movie Servo AF"),
        ])]),
        tag(9, "RecordMode", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[
                (1, "JPEG"),
                (2, "CRW+THM"),
                (3, "AVI+THM"),
                (4, "TIF"),
                (5, "TIF+JPEG"),
                (6, "CR2"),
                (7, "CR2+JPEG"),
                (9, "MOV"),
                (10, "MP4"),
                (11, "CRM"),
                (12, "CR3"),
                (13, "CR3+JPEG"),
                (14, "HIF"),
                (15, "CR3+HIF"),
            ]),
        ]),
        tag(10, "CanonImageSize", &[PrintMap(CANON_IMAGE_SIZE)]),
        tag(11, "EasyMode", &[PrintMap(&[
            (0, "Full auto"),
            (1, "Manual"),
            (2, "Landscape"),
            (3, "Fast shutter"),
            (4, "Slow shutter"),
            (5, "Night"),
            (6, "Gray Scale"),
            (7, "Sepia"),
            (8, "Portrait"),
            (9, "Sports"),
            (10, "Macro"),
            (11, "Black & White"),
            (12, "Pan focus"),
            (13, "Vivid"),
            (14, "Neutral"),
            (15, "Flash Off"),
            (16, "Long Shutter"),
            (17, "Super Macro"),
            (18, "Foliage"),
            (19, "Indoor"),
            (20, "Fireworks"),
            (21, "Beach"),
            (22, "Underwater"),
            (23, "Snow"),
            (24, "Kids & Pets"),
            (25, "Night Snapshot"),
            (26, "Digital Macro"),
            (27, "My Colors"),
            (28, "Movie Snap"),
            (29, "Super Macro 2"),
            (30, "Color Accent"),
            (31, "Color Swap"),
            (32, "Aquarium"),
            (33, "ISO 3200"),
            (34, "ISO 6400"),
            (35, "Creative Light Effect"),
            (36, "Easy"),
            (37, "Quick Shot"),
            (38, "Creative Auto"),
            (39, "Zoom Blur"),
            (40, "Low Light"),
            (41, "Nostalgic"),
            (42, "Super Vivid"),
            (43, "Poster Effect"),
            (44, "Face Self-timer"),
            (45, "Smile"),
            (46, "Wink Self-timer"),
            (47, "Fisheye Effect"),
            (48, "Miniature Effect"),
            (49, "High-speed Burst"),
            (50, "Best Image Selection"),
            (51, "High Dynamic Range"),
            (52, "Handheld Night Scene"),
            (53, "Movie Digest"),
            (54, "Live View Control"),
            (55, "Discreet"),
            (56, "Blur Reduction"),
            (57, "Monochrome"),
            (58, "Toy Camera Effect"),
            (59, "Scene Intelligent Auto"),
            (60, "High-speed Burst HQ"),
            (61, "Smooth Skin"),
            (62, "Soft Focus"),
            (68, "Food"),
            (84, "HDR Art Standard"),
            (85, "HDR Art Vivid"),
            (93, "HDR Art Bold"),
            (257, "Spotlight"),
            (258, "Night 2"),
            (259, "Night+"),
            (260, "Super Night"),
            (261, "Sunset"),
            (263, "Night Scene"),
            (264, "Surface"),
            (265, "Low Light 2"),
        ])]),
        tag(12, "DigitalZoom", &[PrintMap(&[(0, "None"), (1, "2x"), (2, "4x"), (3, "Other")])]),
        tag(13, "Contrast", &[RawConv(|v, _| unless(v == 0x7fff, v)), PrintLookup(&SATURATION)]),
        tag(14, "Saturation", &[RawConv(|v, _| unless(v == 0x7fff, v)), PrintLookup(&SATURATION)]),
        tag(15, "Sharpness", &[
            RawConv(|v, _| unless(v == 0x7fff, v)),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(16, "CameraISO", &[
            RawConv(|v, _| unless(v == 0x7fff, v)),
            ValueConv(|v, _| camera_iso(v, false)),
            ValueConvInv(|v, _| camera_iso(v, true)),
        ]),
        tag(17, "MeteringMode", &[PrintMap(&[
            (0, "Default"),
            (1, "Spot"),
            (2, "Average"),
            (3, "Evaluative"),
            (4, "Partial"),
            (5, "Center-weighted average"),
        ])]),
        tag(18, "FocusRange", &[PrintMap(&[
            (0, "Manual"),
            (1, "Auto"),
            (2, "Not Known"),
            (3, "Macro"),
            (4, "Very Close"),
            (5, "Close"),
            (6, "Middle Range"),
            (7, "Far Range"),
            (8, "Pan Focus"),
            (9, "Super Macro"),
            (10, "Infinity"),
        ])]),
        tag(19, "AFPoint", &[
            RawConv(|v, _| unless(v == 0, v)),
            PrintHex,
            PrintMap(&[
                (0x2005, "Manual AF point selection"),
                (0x3000, "None (MF)"),
                (0x3001, "Auto AF point selection"),
                (0x3002, "Right"),
                (0x3003, "Center"),
                (0x3004, "Left"),
                (0x4001, "Auto AF point selection"),
                (0x4006, "Face Detect"),
            ]),
        ]),
        tag(20, "CanonExposureMode", &[PrintMap(&[
            (0, "Easy"),
            (1, "Program AE"),
            (2, "Shutter speed priority AE"),
            (3, "Aperture-priority AE"),
            (4, "Manual"),
            (5, "Depth-of-field AE"),
            (6, "M-Dep"),
            (7, "Bulb"),
            (8, "Flexible-priority AE"),
        ])]),
        tag(22, "LensType", &[
            Format("int16u"),
            DataMember("LensType"),
            RawConv(|v, cx| if v.truthy() { cx.keep("LensType", v) } else { Undef }),
            ValueConvInv(|v, _| int(v)),
            PrintLookup(&CANON_LENS_TYPES),
        ]),
        tag(23, "MaxFocalLength", &[
            Format("int16u"),
            RawConvInv(|v, cx| v * cx.get("FocalUnits").truthy_or(1)),
            ValueConv(|v, cx| v / cx.get("FocalUnits").truthy_or(1)),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(24, "MinFocalLength", &[
            Format("int16u"),
            RawConvInv(|v, cx| v * cx.get("FocalUnits").truthy_or(1)),
            ValueConv(|v, cx| v / cx.get("FocalUnits").truthy_or(1)),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(25, "FocalUnits", &[
            DataMember("FocalUnits"),
            RawConv(|v, cx| cx.keep("FocalUnits", v)),
            PrintConv(|v, _| cat![v, "/mm"]),
            PrintConvInv(|v, _| re!(r"\s*/?\s*mm").replace(v, "")),
        ]),
        tag(26, "MaxAperture", &[
            RawConv(|v, _| when(v > 0, v)),
            ValueConv(|v, _| exp(canon_ev(v) * LN_2 / 2)),
            ValueConvInv(|v, _| canon_ev_inv(&(ln(v) * 2 / LN_2))),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "MinAperture", &[
            RawConv(|v, _| when(v > 0, v)),
            ValueConv(|v, _| exp(canon_ev(v) * LN_2 / 2)),
            ValueConvInv(|v, _| canon_ev_inv(&(ln(v) * 2 / LN_2))),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(28, "FlashModel", &[Mask(0x7f), RawConv(|v, _| unless(v == 127, v)), PrintMap(FLASH_MODEL)]),
        tag(29, "FlashBits", &[PrintLookup(&Lookup {
            numbers: &[(0, "(none)")],
            bits: Some(&[
                (0, "Manual"),
                (1, "TTL"),
                (2, "A-TTL"),
                (3, "E-TTL"),
                (4, "FP sync enabled"),
                (7, "2nd-curtain sync used"),
                (11, "FP sync used"),
                (13, "Built-in"),
                (14, "External"),
            ]),
            ..Lookup::EMPTY
        })]),
        tag(32, "FocusContinuous", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "Single"), (1, "Continuous"), (8, "Manual")]),
        ]),
        tag(33, "AESetting", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[
                (0, "Normal AE"),
                (1, "Exposure Compensation"),
                (2, "AE Lock"),
                (3, "AE Lock + Exposure Comp."),
                (4, "No AE"),
            ]),
        ]),
        tag(34, "ImageStabilization", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[
                (0, "Off"),
                (1, "On"),
                (2, "Shoot Only"),
                (3, "Panning"),
                (4, "Dynamic"),
                (256, "Off (2)"),
                (257, "On (2)"),
                (258, "Shoot Only (2)"),
                (259, "Panning (2)"),
                (260, "Dynamic (2)"),
            ]),
        ]),
        tag(35, "DisplayAperture", &[
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
        ]),
        tag(36, "ZoomSourceWidth", &[]),
        tag(37, "ZoomTargetWidth", &[]),
        tag(39, "SpotMeteringMode", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "Center"), (1, "AF Point")]),
        ]),
        tag(40, "PhotoEffect", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[
                (0, "Off"),
                (1, "Vivid"),
                (2, "Neutral"),
                (3, "Smooth"),
                (4, "Sepia"),
                (5, "B&W"),
                (6, "Custom"),
                (100, "My Color Data"),
            ]),
        ]),
        tag(41, "ManualFlashOutput", &[
            PrintHex,
            PrintMap(&[(0, "n/a"), (0x500, "Full"), (0x502, "Medium"), (0x504, "Low"), (0x7fff, "n/a")]),
        ]),
        tag(42, "ColorTone", &[RawConv(|v, _| unless(v == 0x7fff, v)), PrintLookup(&SATURATION)]),
        tag(46, "SRAWQuality", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "n/a"), (1, "sRAW1 (mRAW)"), (2, "sRAW2 (sRAW)")]),
        ]),
        tag(50, "FocusBracketing", &[PrintMap(&[(0, "Disable"), (1, "Enable")])]),
        tag(51, "Clarity", &[PrintLookup(&Lookup {
            numbers: &[(32767, "n/a")],
            other: Some(|v, _, _| v.clone()),
            ..Lookup::EMPTY
        })]),
        tag(52, "HDR-PQ", &[PrintMap(&[(-1, "n/a"), (0, "Off"), (1, "On")])]),
        tag(69, "BlackoutFreeShooting", &[
            Condition(|cx| re!(r"\bEOS R5m2$").is_match(cx.model())),
            PrintMap(&[(0, "On"), (1, "Off")]),
        ]),
    ],
    ..TableDef::binary_rw("Canon::CameraSettings")
};

/// Color balance information (MakerNotes tag 0xa9)
pub static COLOR_BALANCE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(1, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(5, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(9, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(13, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(17, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(21, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(25, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        choice(id(29), &[
            info("WB_RGGBLevelsCustom", &[
                Condition(|cx| !re!(r"EOS D60\b").is_match(cx.model())),
                Format("int16s[4]"),
            ]),
            info("BlackLevels", &[Format("int16s[4]")]),
        ]),
        tag(33, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(37, "WB_RGGBBlackLevels", &[Format("int16s[4]")]),
    ],
    ..TableDef::binary_rw("Canon::ColorBalance")
};

/// Color calibration.
pub static COLOR_CALIB: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "CameraColorCalibration01", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(4, "CameraColorCalibration02", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(8, "CameraColorCalibration03", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(12, "CameraColorCalibration04", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(16, "CameraColorCalibration05", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(20, "CameraColorCalibration06", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(24, "CameraColorCalibration07", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(28, "CameraColorCalibration08", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(32, "CameraColorCalibration09", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(36, "CameraColorCalibration10", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(40, "CameraColorCalibration11", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(44, "CameraColorCalibration12", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(48, "CameraColorCalibration13", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(52, "CameraColorCalibration14", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(56, "CameraColorCalibration15", &[
            Unknown,
            Format("int16s[4]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
    ],
    ..TableDef::binary_rw("Canon::ColorCalib")
};

/// Color calibration2.
pub static COLOR_CALIB2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "CameraColorCalibration01", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(5, "CameraColorCalibration02", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(10, "CameraColorCalibration03", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(15, "CameraColorCalibration04", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(20, "CameraColorCalibration05", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(25, "CameraColorCalibration06", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(30, "CameraColorCalibration07", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(35, "CameraColorCalibration08", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(40, "CameraColorCalibration09", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(45, "CameraColorCalibration10", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(50, "CameraColorCalibration11", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(55, "CameraColorCalibration12", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(60, "CameraColorCalibration13", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(65, "CameraColorCalibration14", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
        tag(70, "CameraColorCalibration15", &[
            Unknown,
            Format("int16s[5]"),
            PrintConv(|v, _| sprintf!("%4d %4d %4d %4d (%dK)", v.words())),
            PrintConvInv(camera_color_calibration01_print_inv),
        ]),
    ],
    ..TableDef::binary_rw("Canon::ColorCalib2")
};

/// Color coefficients.
pub static COLOR_COEFS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(4, "ColorTempAsShot", &[]),
        tag(5, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(9, "ColorTempAuto", &[]),
        tag(10, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(14, "ColorTempMeasured", &[]),
        tag(15, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(19, "ColorTempUnknown", &[Unknown]),
        tag(20, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(24, "ColorTempDaylight", &[]),
        tag(25, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(29, "ColorTempShade", &[]),
        tag(30, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(34, "ColorTempCloudy", &[]),
        tag(35, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(39, "ColorTempTungsten", &[]),
        tag(40, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(44, "ColorTempFluorescent", &[]),
        tag(45, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(49, "ColorTempKelvin", &[]),
        tag(50, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(54, "ColorTempFlash", &[]),
        tag(55, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(59, "ColorTempUnknown2", &[Unknown]),
        tag(60, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(64, "ColorTempUnknown3", &[Unknown]),
        tag(65, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(69, "ColorTempUnknown4", &[Unknown]),
        tag(70, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(74, "ColorTempUnknown5", &[Unknown]),
        tag(75, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(79, "ColorTempUnknown6", &[Unknown]),
        tag(80, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(84, "ColorTempUnknown7", &[Unknown]),
        tag(85, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(89, "ColorTempUnknown8", &[Unknown]),
        tag(90, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(94, "ColorTempUnknown9", &[Unknown]),
        tag(95, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(99, "ColorTempUnknown10", &[Unknown]),
        tag(100, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(104, "ColorTempUnknown11", &[Unknown]),
        tag(105, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(109, "ColorTempUnknown12", &[Unknown]),
        tag(110, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(114, "ColorTempUnknown13", &[Unknown]),
    ],
    ..TableDef::binary_rw("Canon::ColorCoefs")
};

/// Color coefficients.
pub static COLOR_COEFS2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(7, "ColorTempAsShot", &[]),
        tag(8, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(15, "ColorTempAuto", &[]),
        tag(16, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(23, "ColorTempMeasured", &[]),
        tag(24, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(31, "ColorTempUnknown", &[Unknown]),
        tag(32, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(39, "ColorTempDaylight", &[]),
        tag(40, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(47, "ColorTempShade", &[]),
        tag(48, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(55, "ColorTempCloudy", &[]),
        tag(56, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(63, "ColorTempTungsten", &[]),
        tag(64, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(71, "ColorTempFluorescent", &[]),
        tag(72, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(79, "ColorTempKelvin", &[]),
        tag(80, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(87, "ColorTempFlash", &[]),
        tag(88, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(95, "ColorTempUnknown2", &[Unknown]),
        tag(96, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(103, "ColorTempUnknown3", &[Unknown]),
        tag(104, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(111, "ColorTempUnknown4", &[Unknown]),
        tag(112, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(119, "ColorTempUnknown5", &[Unknown]),
        tag(120, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(127, "ColorTempUnknown6", &[Unknown]),
        tag(128, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(135, "ColorTempUnknown7", &[Unknown]),
        tag(136, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(143, "ColorTempUnknown8", &[Unknown]),
        tag(144, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(151, "ColorTempUnknown9", &[Unknown]),
        tag(152, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(159, "ColorTempUnknown10", &[Unknown]),
        tag(160, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(167, "ColorTempUnknown11", &[Unknown]),
        tag(168, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(175, "ColorTempUnknown12", &[Unknown]),
        tag(176, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(183, "ColorTempUnknown13", &[Unknown]),
    ],
    ..TableDef::binary_rw("Canon::ColorCoefs2")
};

/// Color data (MakerNotes tag 0x4001, count=582)
pub static COLOR_DATA1: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(75)],
    tags: &[
        tag(25, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(29, "ColorTempAsShot", &[]),
        tag(30, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(34, "ColorTempAuto", &[]),
        tag(35, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(39, "ColorTempDaylight", &[]),
        tag(40, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(44, "ColorTempShade", &[]),
        tag(45, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(49, "ColorTempCloudy", &[]),
        tag(50, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(54, "ColorTempTungsten", &[]),
        tag(55, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(59, "ColorTempFluorescent", &[]),
        tag(60, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(64, "ColorTempFlash", &[]),
        tag(65, "WB_RGGBLevelsCustom1", &[Format("int16s[4]")]),
        tag(69, "ColorTempCustom1", &[]),
        tag(70, "WB_RGGBLevelsCustom2", &[Format("int16s[4]")]),
        tag(74, "ColorTempCustom2", &[]),
        tag(75, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
    ],
    ..TableDef::binary_rw("Canon::ColorData1")
};

/// Color data (MakerNotes tag 0x4001, count=2024,3656) (same as ColorData9 but shifted up by 0x0e, ref.
pub static COLOR_DATA10: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    is_sub_dir: &[id(280)],
    tags: &[
        tag(0, "ColorDataVersion", &[
            DataMember("ColorDataVersion"),
            RawConv(|v, cx| cx.keep("ColorDataVersion", v)),
            PrintMap(&[(32, "32 (1DXmkIII)"), (33, "33 (R5/R6)")]),
        ]),
        tag(85, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(89, "ColorTempAsShot", &[]),
        tag(90, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(94, "ColorTempAuto", &[]),
        tag(95, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(99, "ColorTempMeasured", &[]),
        tag(100, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(104, "ColorTempUnknown", &[Unknown]),
        tag(105, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(109, "ColorTempUnknown2", &[Unknown]),
        tag(110, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(114, "ColorTempUnknown3", &[Unknown]),
        tag(115, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(119, "ColorTempUnknown4", &[Unknown]),
        tag(120, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(124, "ColorTempUnknown5", &[Unknown]),
        tag(125, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(129, "ColorTempUnknown6", &[Unknown]),
        tag(130, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(134, "ColorTempUnknown7", &[Unknown]),
        tag(135, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(139, "ColorTempUnknown8", &[Unknown]),
        tag(140, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(144, "ColorTempUnknown9", &[Unknown]),
        tag(145, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(149, "ColorTempUnknown10", &[Unknown]),
        tag(150, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(154, "ColorTempDaylight", &[]),
        tag(155, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(159, "ColorTempShade", &[]),
        tag(160, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(164, "ColorTempCloudy", &[]),
        tag(165, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(169, "ColorTempTungsten", &[]),
        tag(170, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(174, "ColorTempFluorescent", &[]),
        tag(175, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(179, "ColorTempKelvin", &[]),
        tag(180, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(184, "ColorTempFlash", &[]),
        tag(185, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(189, "ColorTempUnknown11", &[Unknown]),
        tag(190, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(194, "ColorTempUnknown12", &[Unknown]),
        tag(195, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(199, "ColorTempUnknown13", &[Unknown]),
        tag(200, "WB_RGGBLevelsUnknown14", &[Unknown, Format("int16s[4]")]),
        tag(204, "ColorTempUnknown14", &[Unknown]),
        tag(205, "WB_RGGBLevelsUnknown15", &[Unknown, Format("int16s[4]")]),
        tag(209, "ColorTempUnknown15", &[Unknown]),
        tag(210, "WB_RGGBLevelsUnknown16", &[Unknown, Format("int16s[4]")]),
        tag(214, "ColorTempUnknown16", &[Unknown]),
        tag(215, "WB_RGGBLevelsUnknown17", &[Unknown, Format("int16s[4]")]),
        tag(219, "ColorTempUnknown17", &[Unknown]),
        tag(220, "WB_RGGBLevelsUnknown18", &[Unknown, Format("int16s[4]")]),
        tag(224, "ColorTempUnknown18", &[Unknown]),
        tag(225, "WB_RGGBLevelsUnknown19", &[Unknown, Format("int16s[4]")]),
        tag(229, "ColorTempUnknown19", &[Unknown]),
        tag(230, "WB_RGGBLevelsUnknown20", &[Unknown, Format("int16s[4]")]),
        tag(234, "ColorTempUnknown20", &[Unknown]),
        tag(235, "WB_RGGBLevelsUnknown21", &[Unknown, Format("int16s[4]")]),
        tag(239, "ColorTempUnknown21", &[Unknown]),
        tag(240, "WB_RGGBLevelsUnknown22", &[Unknown, Format("int16s[4]")]),
        tag(244, "ColorTempUnknown22", &[Unknown]),
        tag(245, "WB_RGGBLevelsUnknown23", &[Unknown, Format("int16s[4]")]),
        tag(249, "ColorTempUnknown23", &[Unknown]),
        tag(250, "WB_RGGBLevelsUnknown24", &[Unknown, Format("int16s[4]")]),
        tag(254, "ColorTempUnknown24", &[Unknown]),
        tag(255, "WB_RGGBLevelsUnknown25", &[Unknown, Format("int16s[4]")]),
        tag(259, "ColorTempUnknown25", &[Unknown]),
        tag(260, "WB_RGGBLevelsUnknown26", &[Unknown, Format("int16s[4]")]),
        tag(264, "ColorTempUnknown26", &[Unknown]),
        tag(265, "WB_RGGBLevelsUnknown27", &[Unknown, Format("int16s[4]")]),
        tag(269, "ColorTempUnknown27", &[Unknown]),
        tag(270, "WB_RGGBLevelsUnknown28", &[Unknown, Format("int16s[4]")]),
        tag(274, "ColorTempUnknown28", &[Unknown]),
        tag(275, "WB_RGGBLevelsUnknown29", &[Unknown, Format("int16s[4]")]),
        tag(279, "ColorTempUnknown29", &[Unknown]),
        tag(280, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(343, "PerChannelBlackLevel", &[Format("int16u[4]")]),
        tag(665, "FlashOutput", &[
            ValueConv(|v, _| if v >= 255 { 255.into() } else { exp((v - 200) / 16 * LN_2) }),
            ValueConvInv(|v, _| if v == 255 { 255.into() } else { 200 + ln(v) * 16 / LN_2 }),
            PrintConv(flash_output_print),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(666, "FlashBatteryLevel", &[
            PrintConv(|v, _| if v.truthy() { sprintf!("%.2fV", v * 5 / 186) } else { "n/a".into() }),
            PrintConvInv(flash_battery_level_print_inv),
        ]),
        tag(810, "NormalWhiteLevel", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(811, "SpecularWhiteLevel", &[Format("int16u")]),
        tag(812, "LinearityUpperMargin", &[Format("int16u")]),
    ],
    ..TableDef::binary_rw("Canon::ColorData10")
};

/// Color data (MakerNotes tag 0x4001, count=3973/3778, ref.
pub static COLOR_DATA11: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    is_sub_dir: &[id(300)],
    tags: &[
        tag(0, "ColorDataVersion", &[
            DataMember("ColorDataVersion"),
            RawConv(|v, cx| cx.keep("ColorDataVersion", v)),
            PrintMap(&[(34, "34 (R3)"), (48, "48 (R7/R10/R50/R6mkII)")]),
        ]),
        tag(105, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(109, "ColorTempAsShot", &[]),
        tag(110, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(114, "ColorTempAuto", &[]),
        tag(115, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(119, "ColorTempMeasured", &[]),
        tag(120, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(124, "ColorTempUnknown", &[Unknown]),
        tag(125, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(129, "ColorTempUnknown2", &[Unknown]),
        tag(130, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(134, "ColorTempUnknown3", &[Unknown]),
        tag(135, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(139, "ColorTempUnknown4", &[Unknown]),
        tag(140, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(144, "ColorTempUnknown5", &[Unknown]),
        tag(145, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(149, "ColorTempUnknown6", &[Unknown]),
        tag(150, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(154, "ColorTempUnknown7", &[Unknown]),
        tag(155, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(159, "ColorTempUnknown8", &[Unknown]),
        tag(160, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(164, "ColorTempUnknown9", &[Unknown]),
        tag(165, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(169, "ColorTempUnknown10", &[Unknown]),
        tag(170, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(174, "ColorTempUnknown11", &[Unknown]),
        tag(175, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(179, "ColorTempUnknown12", &[Unknown]),
        tag(180, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(184, "ColorTempUnknown13", &[Unknown]),
        tag(185, "WB_RGGBLevelsUnknown14", &[Unknown, Format("int16s[4]")]),
        tag(189, "ColorTempUnknown14", &[Unknown]),
        tag(190, "WB_RGGBLevelsUnknown15", &[Unknown, Format("int16s[4]")]),
        tag(194, "ColorTempUnknown15", &[Unknown]),
        tag(195, "WB_RGGBLevelsUnknown16", &[Unknown, Format("int16s[4]")]),
        tag(199, "ColorTempUnknown16", &[Unknown]),
        tag(200, "WB_RGGBLevelsUnknown17", &[Unknown, Format("int16s[4]")]),
        tag(204, "ColorTempUnknown17", &[Unknown]),
        tag(205, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(209, "ColorTempDaylight", &[]),
        tag(210, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(214, "ColorTempShade", &[]),
        tag(215, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(219, "ColorTempCloudy", &[]),
        tag(220, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(224, "ColorTempTungsten", &[]),
        tag(225, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(229, "ColorTempFluorescent", &[]),
        tag(230, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(234, "ColorTempKelvin", &[]),
        tag(235, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(239, "ColorTempFlash", &[]),
        tag(240, "WB_RGGBLevelsUnknown18", &[Unknown, Format("int16s[4]")]),
        tag(244, "ColorTempUnknown18", &[Unknown]),
        tag(245, "WB_RGGBLevelsUnknown19", &[Unknown, Format("int16s[4]")]),
        tag(249, "ColorTempUnknown19", &[Unknown]),
        tag(250, "WB_RGGBLevelsUnknown20", &[Unknown, Format("int16s[4]")]),
        tag(254, "ColorTempUnknown20", &[Unknown]),
        tag(255, "WB_RGGBLevelsUnknown21", &[Unknown, Format("int16s[4]")]),
        tag(259, "ColorTempUnknown21", &[Unknown]),
        tag(260, "WB_RGGBLevelsUnknown22", &[Unknown, Format("int16s[4]")]),
        tag(264, "ColorTempUnknown22", &[Unknown]),
        tag(265, "WB_RGGBLevelsUnknown23", &[Unknown, Format("int16s[4]")]),
        tag(269, "ColorTempUnknown23", &[Unknown]),
        tag(270, "WB_RGGBLevelsUnknown24", &[Unknown, Format("int16s[4]")]),
        tag(274, "ColorTempUnknown24", &[Unknown]),
        tag(275, "WB_RGGBLevelsUnknown25", &[Unknown, Format("int16s[4]")]),
        tag(279, "ColorTempUnknown25", &[Unknown]),
        tag(280, "WB_RGGBLevelsUnknown26", &[Unknown, Format("int16s[4]")]),
        tag(284, "ColorTempUnknown26", &[Unknown]),
        tag(285, "WB_RGGBLevelsUnknown27", &[Unknown, Format("int16s[4]")]),
        tag(289, "ColorTempUnknown27", &[Unknown]),
        tag(290, "WB_RGGBLevelsUnknown28", &[Unknown, Format("int16s[4]")]),
        tag(294, "ColorTempUnknown28", &[Unknown]),
        tag(300, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(363, "PerChannelBlackLevel", &[Format("int16u[4]")]),
        tag(640, "NormalWhiteLevel", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(641, "SpecularWhiteLevel", &[Format("int16u")]),
        tag(642, "LinearityUpperMargin", &[Format("int16u")]),
    ],
    ..TableDef::binary_rw("Canon::ColorData11")
};

/// Color data (MakerNotes tag 0x4001, count=4528/3778/3447, ref.
pub static COLOR_DATA12: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    is_sub_dir: &[id(320)],
    tags: &[
        tag(0, "ColorDataVersion", &[
            DataMember("ColorDataVersion"),
            RawConv(|v, cx| cx.keep("ColorDataVersion", v)),
            PrintMap(&[(64, "64 (R1/R5mkII)"), (65, "65 (R50V)"), (66, "66 (R6mkIII)"), (67, "67 (R8mkII)")]),
        ]),
        tag(105, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(109, "ColorTempAsShot", &[]),
        tag(110, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(114, "ColorTempDaylight", &[]),
        tag(115, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(119, "ColorTempShade", &[]),
        tag(120, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(124, "ColorTempCloudy", &[]),
        tag(125, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(129, "ColorTempTungsten", &[]),
        tag(130, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(134, "ColorTempFluorescent", &[]),
        tag(135, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(139, "ColorTempFlash", &[]),
        tag(140, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(144, "ColorTempUnknown2", &[Unknown]),
        tag(145, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(149, "ColorTempUnknown3", &[Unknown]),
        tag(150, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(154, "ColorTempUnknown4", &[Unknown]),
        tag(155, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(159, "ColorTempUnknown5", &[Unknown]),
        tag(160, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(164, "ColorTempUnknown6", &[Unknown]),
        tag(165, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(169, "ColorTempUnknown7", &[Unknown]),
        tag(170, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(174, "ColorTempUnknown8", &[Unknown]),
        tag(175, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(179, "ColorTempUnknown9", &[Unknown]),
        tag(180, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(184, "ColorTempUnknown10", &[Unknown]),
        tag(185, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(189, "ColorTempUnknown11", &[Unknown]),
        tag(190, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(194, "ColorTempUnknown12", &[Unknown]),
        tag(195, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(199, "ColorTempUnknown13", &[Unknown]),
        tag(200, "WB_RGGBLevelsUnknown14", &[Unknown, Format("int16s[4]")]),
        tag(204, "ColorTempUnknown14", &[Unknown]),
        tag(205, "WB_RGGBLevelsUnknown15", &[Unknown, Format("int16s[4]")]),
        tag(209, "ColorTempUnknown15", &[Unknown]),
        tag(210, "WB_RGGBLevelsUnknown16", &[Unknown, Format("int16s[4]")]),
        tag(214, "ColorTempUnknown16", &[Unknown]),
        tag(215, "WB_RGGBLevelsUnknown17", &[Unknown, Format("int16s[4]")]),
        tag(219, "ColorTempUnknown17", &[Unknown]),
        tag(220, "WB_RGGBLevelsUnknown18", &[Unknown, Format("int16s[4]")]),
        tag(224, "ColorTempUnknown18", &[Unknown]),
        tag(225, "WB_RGGBLevelsUnknown19", &[Unknown, Format("int16s[4]")]),
        tag(229, "ColorTempUnknown19", &[Unknown]),
        tag(230, "WB_RGGBLevelsUnknown20", &[Unknown, Format("int16s[4]")]),
        tag(234, "ColorTempUnknown20", &[Unknown]),
        tag(235, "WB_RGGBLevelsUnknown21", &[Unknown, Format("int16s[4]")]),
        tag(239, "ColorTempUnknown21", &[Unknown]),
        tag(240, "WB_RGGBLevelsUnknown22", &[Unknown, Format("int16s[4]")]),
        tag(244, "ColorTempUnknown22", &[Unknown]),
        tag(245, "WB_RGGBLevelsUnknown23", &[Unknown, Format("int16s[4]")]),
        tag(249, "ColorTempUnknown23", &[Unknown]),
        tag(250, "WB_RGGBLevelsUnknown24", &[Unknown, Format("int16s[4]")]),
        tag(254, "ColorTempUnknown24", &[Unknown]),
        tag(255, "WB_RGGBLevelsUnknown25", &[Unknown, Format("int16s[4]")]),
        tag(259, "ColorTempUnknown25", &[Unknown]),
        tag(260, "WB_RGGBLevelsUnknown26", &[Unknown, Format("int16s[4]")]),
        tag(264, "ColorTempUnknown26", &[Unknown]),
        tag(265, "WB_RGGBLevelsUnknown27", &[Unknown, Format("int16s[4]")]),
        tag(269, "ColorTempUnknown27", &[Unknown]),
        tag(270, "WB_RGGBLevelsUnknown28", &[Unknown, Format("int16s[4]")]),
        tag(274, "ColorTempUnknown28", &[Unknown]),
        tag(275, "WB_RGGBLevelsUnknown29", &[Unknown, Format("int16s[4]")]),
        tag(279, "ColorTempUnknown29", &[Unknown]),
        tag(280, "WB_RGGBLevelsUnknown30", &[Unknown, Format("int16s[4]")]),
        tag(284, "ColorTempUnknown30", &[Unknown]),
        tag(285, "WB_RGGBLevelsUnknown31", &[Unknown, Format("int16s[4]")]),
        tag(289, "ColorTempUnknown31", &[Unknown]),
        tag(290, "WB_RGGBLevelsUnknown32", &[Unknown, Format("int16s[4]")]),
        tag(294, "ColorTempUnknown32", &[Unknown]),
        tag(295, "WB_RGGBLevelsUnknown33", &[Unknown, Format("int16s[4]")]),
        tag(299, "ColorTempUnknown33", &[Unknown]),
        tag(320, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(383, "PerChannelBlackLevel", &[Format("int16u[4]")]),
        tag(515, "FlashOutput", &[
            ValueConv(|v, _| if v >= 255 { 255.into() } else { exp((v - 200) / 16 * LN_2) }),
            ValueConvInv(|v, _| if v == 255 { 255.into() } else { 200 + ln(v) * 16 / LN_2 }),
            PrintConv(flash_output_print),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(516, "FlashBatteryLevel", &[
            PrintConv(|v, _| if v.truthy() { sprintf!("%.2fV", v * 5 / 186) } else { "n/a".into() }),
            PrintConvInv(flash_battery_level_print_inv),
        ]),
        tag(660, "NormalWhiteLevel", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(661, "SpecularWhiteLevel", &[Format("int16u")]),
        tag(662, "LinearityUpperMargin", &[Format("int16u")]),
    ],
    ..TableDef::binary_rw("Canon::ColorData12")
};

/// Color data (MakerNotes tag 0x4001, count=653)
pub static COLOR_DATA2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(164)],
    tags: &[
        tag(24, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(28, "ColorTempAuto", &[]),
        tag(29, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(33, "ColorTempUnknown", &[Unknown]),
        tag(34, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(38, "ColorTempAsShot", &[]),
        tag(39, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(43, "ColorTempDaylight", &[]),
        tag(44, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(48, "ColorTempShade", &[]),
        tag(49, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(53, "ColorTempCloudy", &[]),
        tag(54, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(58, "ColorTempTungsten", &[]),
        tag(59, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(63, "ColorTempFluorescent", &[]),
        tag(64, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(68, "ColorTempKelvin", &[]),
        tag(69, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(73, "ColorTempFlash", &[]),
        tag(74, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(78, "ColorTempUnknown2", &[Unknown]),
        tag(79, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(83, "ColorTempUnknown3", &[Unknown]),
        tag(84, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(88, "ColorTempUnknown4", &[Unknown]),
        tag(89, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(93, "ColorTempUnknown5", &[Unknown]),
        tag(94, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(98, "ColorTempUnknown6", &[Unknown]),
        tag(99, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(103, "ColorTempUnknown7", &[Unknown]),
        tag(104, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(108, "ColorTempUnknown8", &[Unknown]),
        tag(109, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(113, "ColorTempUnknown9", &[Unknown]),
        tag(114, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(118, "ColorTempUnknown10", &[Unknown]),
        tag(119, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(123, "ColorTempUnknown11", &[Unknown]),
        tag(124, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(128, "ColorTempUnknown12", &[Unknown]),
        tag(129, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(133, "ColorTempUnknown13", &[Unknown]),
        tag(134, "WB_RGGBLevelsUnknown14", &[Unknown, Format("int16s[4]")]),
        tag(138, "ColorTempUnknown14", &[Unknown]),
        tag(139, "WB_RGGBLevelsUnknown15", &[Unknown, Format("int16s[4]")]),
        tag(143, "ColorTempUnknown15", &[Unknown]),
        tag(144, "WB_RGGBLevelsPC1", &[Format("int16s[4]")]),
        tag(148, "ColorTempPC1", &[]),
        tag(149, "WB_RGGBLevelsPC2", &[Format("int16s[4]")]),
        tag(153, "ColorTempPC2", &[]),
        tag(154, "WB_RGGBLevelsPC3", &[Format("int16s[4]")]),
        tag(158, "ColorTempPC3", &[]),
        tag(159, "WB_RGGBLevelsUnknown16", &[Unknown, Format("int16s[4]")]),
        tag(163, "ColorTempUnknown16", &[Unknown]),
        tag(164, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(618, "RawMeasuredRGGB", &[
            Format("int32u[4]"),
            ValueConv(|v, _| swap_words(v).into()),
            ValueConvInv(|v, _| swap_words(v).into()),
        ]),
    ],
    ..TableDef::binary_rw("Canon::ColorData2")
};

/// Color data (MakerNotes tag 0x4001, count=796)
pub static COLOR_DATA3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(133)],
    tags: &[
        tag(0, "ColorDataVersion", &[PrintMap(&[(1, "1 (1DmkIIN/5D/30D/400D)")])]),
        tag(63, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(67, "ColorTempAsShot", &[]),
        tag(68, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(72, "ColorTempAuto", &[]),
        tag(73, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(77, "ColorTempMeasured", &[]),
        tag(78, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(82, "ColorTempDaylight", &[]),
        tag(83, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(87, "ColorTempShade", &[]),
        tag(88, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(92, "ColorTempCloudy", &[]),
        tag(93, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(97, "ColorTempTungsten", &[]),
        tag(98, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(102, "ColorTempFluorescent", &[]),
        tag(103, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(107, "ColorTempKelvin", &[]),
        tag(108, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(112, "ColorTempFlash", &[]),
        tag(113, "WB_RGGBLevelsPC1", &[Format("int16s[4]")]),
        tag(117, "ColorTempPC1", &[]),
        tag(118, "WB_RGGBLevelsPC2", &[Format("int16s[4]")]),
        tag(122, "ColorTempPC2", &[]),
        tag(123, "WB_RGGBLevelsPC3", &[Format("int16s[4]")]),
        tag(127, "ColorTempPC3", &[]),
        tag(128, "WB_RGGBLevelsCustom", &[Format("int16s[4]")]),
        tag(132, "ColorTempCustom", &[]),
        tag(133, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(196, "PerChannelBlackLevel", &[Format("int16u[4]")]),
        tag(584, "FlashOutput", &[
            ValueConv(|v, _| if v >= 255 { 255.into() } else { exp((v - 200) / 16 * LN_2) }),
            ValueConvInv(|v, _| if v == 255 { 255.into() } else { 200 + ln(v) * 16 / LN_2 }),
            PrintConv(flash_output_print),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(585, "FlashBatteryLevel", &[
            PrintConv(|v, _| if v.truthy() { sprintf!("%.2fV", v * 5 / 186) } else { "n/a".into() }),
            PrintConvInv(flash_battery_level_print_inv),
        ]),
        tag(586, "ColorTempFlashData", &[RawConv(|v, _| unless(v < 2000 || v > 12000, v))]),
        tag(647, "MeasuredRGGBData", &[
            Format("int32u[4]"),
            ValueConv(|v, _| swap_words(v).into()),
            ValueConvInv(|v, _| swap_words(v).into()),
        ]),
    ],
    ..TableDef::binary_rw("Canon::ColorData3")
};

/// Color data (MakerNotes tag 0x4001, count=674|692|702|1227|1250|1251|1337|1338|1346)
pub static COLOR_DATA4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    is_sub_dir: &[id(63), id(168)],
    tags: &[
        tag(0, "ColorDataVersion", &[
            DataMember("ColorDataVersion"),
            RawConv(|v, cx| cx.keep("ColorDataVersion", v)),
            PrintMap(&[
                (2, "2 (1DmkIII)"),
                (3, "3 (40D)"),
                (4, "4 (1DSmkIII)"),
                (5, "5 (450D/1000D)"),
                (6, "6 (50D/5DmkII)"),
                (7, "7 (500D/550D/7D/1DmkIV)"),
                (9, "9 (60D/1100D)"),
            ]),
        ]),
        tag(63, "ColorCoefs", &[Format("undef[210]"), SubTable(&COLOR_COEFS)]),
        tag(168, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(231, "AverageBlackLevel", &[Format("int16u[4]")]),
        tag(619, "FlashOutput", &[
            ValueConv(|v, _| if v >= 255 { 255.into() } else { exp((v - 200) / 16 * LN_2) }),
            ValueConvInv(|v, _| if v == 255 { 255.into() } else { 200 + ln(v) * 16 / LN_2 }),
            PrintConv(flash_output_print),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(620, "FlashBatteryLevel", &[
            PrintConv(|v, _| if v.truthy() { sprintf!("%.2fV", v * 5 / 186) } else { "n/a".into() }),
            PrintConvInv(flash_battery_level_print_inv),
        ]),
        tag(640, "RawMeasuredRGGB", &[
            Format("int32u[4]"),
            ValueConv(|v, _| swap_words(v).into()),
            ValueConvInv(|v, _| swap_words(v).into()),
        ]),
        tag(692, "PerChannelBlackLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 4 || cx.get("ColorDataVersion") == 5),
            Format("int16u[4]"),
        ]),
        tag(696, "NormalWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 4 || cx.get("ColorDataVersion") == 5),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(697, "SpecularWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 4 || cx.get("ColorDataVersion") == 5),
            Format("int16u"),
        ]),
        tag(698, "LinearityUpperMargin", &[
            Condition(|cx| cx.get("ColorDataVersion") == 4 || cx.get("ColorDataVersion") == 5),
            Format("int16u"),
        ]),
        tag(715, "PerChannelBlackLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 6 || cx.get("ColorDataVersion") == 7),
            Format("int16u[4]"),
        ]),
        choice(id(719), &[
            info("NormalWhiteLevel", &[
                Condition(|cx| cx.get("ColorDataVersion") == 6 || cx.get("ColorDataVersion") == 7),
                Format("int16u"),
                RawConv(|v, _| when(v.truthy(), v)),
            ]),
            info("PerChannelBlackLevel", &[Condition(|cx| cx.get("ColorDataVersion") == 9), Format("int16u[4]")]),
        ]),
        tag(720, "SpecularWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 6 || cx.get("ColorDataVersion") == 7),
            Format("int16u"),
        ]),
        tag(721, "LinearityUpperMargin", &[
            Condition(|cx| cx.get("ColorDataVersion") == 6 || cx.get("ColorDataVersion") == 7),
            Format("int16u"),
        ]),
        tag(723, "NormalWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 9),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(724, "SpecularWhiteLevel", &[Condition(|cx| cx.get("ColorDataVersion") == 9), Format("int16u")]),
        tag(725, "LinearityUpperMargin", &[Condition(|cx| cx.get("ColorDataVersion") == 9), Format("int16u")]),
    ],
    ..TableDef::binary_rw("Canon::ColorData4")
};

/// Color data (MakerNotes tag 0x4001, count=5120)
pub static COLOR_DATA5: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    is_sub_dir: &[id(71), id(186), id(255)],
    tags: &[
        tag(0, "ColorDataVersion", &[
            DataMember("ColorDataVersion"),
            RawConv(|v, cx| cx.keep("ColorDataVersion", v)),
            PrintMap(&[(-4, "-4 (M100/M5/M6)"), (-3, "-3 (M10/M3)")]),
        ]),
        choice(id(71), &[
            info("ColorCoefs", &[
                Condition(|cx| cx.get("ColorDataVersion") == -3),
                Format("undef[230]"),
                SubTable(&COLOR_COEFS),
            ]),
            info("ColorCoefs2", &[
                Condition(|cx| cx.get("ColorDataVersion") == -4),
                Format("undef[368]"),
                SubTable(&COLOR_COEFS2),
            ]),
        ]),
        tag(186, "ColorCalib2", &[
            Condition(|cx| cx.get("ColorDataVersion") == -3),
            Unknown,
            Format("undef[150]"),
            SubTable(&COLOR_CALIB2),
        ]),
        tag(255, "ColorCalib2", &[
            Condition(|cx| cx.get("ColorDataVersion") == -4),
            Unknown,
            Format("undef[150]"),
            SubTable(&COLOR_CALIB2),
        ]),
        tag(264, "PerChannelBlackLevel", &[Condition(|cx| cx.get("ColorDataVersion") == -3), Format("int16s[4]")]),
        tag(333, "PerChannelBlackLevel", &[Condition(|cx| cx.get("ColorDataVersion") == -4), Format("int16s[4]")]),
        tag(662, "SpecularWhiteLevel", &[Condition(|cx| cx.get("ColorDataVersion") == -3), Format("int16u")]),
        tag(1385, "NormalWhiteLevel", &[Condition(|cx| cx.get("ColorDataVersion") == -4), Format("int16u")]),
        tag(1386, "SpecularWhiteLevel", &[Condition(|cx| cx.get("ColorDataVersion") == -4), Format("int16u")]),
    ],
    ..TableDef::binary_rw("Canon::ColorData5")
};

/// Color data (MakerNotes tag 0x4001, count=1273|1275)
pub static COLOR_DATA6: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(188)],
    tags: &[
        tag(0, "ColorDataVersion", &[PrintMap(&[(10, "10 (600D/1200D)")])]),
        tag(63, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(67, "ColorTempAsShot", &[]),
        tag(68, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(72, "ColorTempAuto", &[]),
        tag(73, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(77, "ColorTempMeasured", &[]),
        tag(78, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(82, "ColorTempUnknown", &[Unknown]),
        tag(83, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(87, "ColorTempUnknown2", &[Unknown]),
        tag(88, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(92, "ColorTempUnknown3", &[Unknown]),
        tag(93, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(97, "ColorTempUnknown4", &[Unknown]),
        tag(98, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(102, "ColorTempUnknown5", &[Unknown]),
        tag(103, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(107, "ColorTempDaylight", &[]),
        tag(108, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(112, "ColorTempShade", &[]),
        tag(113, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(117, "ColorTempCloudy", &[]),
        tag(118, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(122, "ColorTempTungsten", &[]),
        tag(123, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(127, "ColorTempFluorescent", &[]),
        tag(128, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(132, "ColorTempKelvin", &[]),
        tag(133, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(137, "ColorTempFlash", &[]),
        tag(138, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(142, "ColorTempUnknown6", &[Unknown]),
        tag(143, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(147, "ColorTempUnknown7", &[Unknown]),
        tag(148, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(152, "ColorTempUnknown8", &[Unknown]),
        tag(153, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(157, "ColorTempUnknown9", &[Unknown]),
        tag(158, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(162, "ColorTempUnknown10", &[Unknown]),
        tag(163, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(167, "ColorTempUnknown11", &[Unknown]),
        tag(168, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(172, "ColorTempUnknown12", &[Unknown]),
        tag(173, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(177, "ColorTempUnknown13", &[Unknown]),
        tag(178, "WB_RGGBLevelsUnknown14", &[Unknown, Format("int16s[4]")]),
        tag(182, "ColorTempUnknown14", &[Unknown]),
        tag(183, "WB_RGGBLevelsUnknown15", &[Unknown, Format("int16s[4]")]),
        tag(187, "ColorTempUnknown15", &[Unknown]),
        tag(188, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(251, "AverageBlackLevel", &[Format("int16u[4]")]),
        tag(404, "RawMeasuredRGGB", &[
            Format("int32u[4]"),
            ValueConv(|v, _| swap_words(v).into()),
            ValueConvInv(|v, _| swap_words(v).into()),
        ]),
        tag(479, "PerChannelBlackLevel", &[Format("int16u[4]")]),
        tag(483, "NormalWhiteLevel", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(484, "SpecularWhiteLevel", &[Format("int16u")]),
        tag(485, "LinearityUpperMargin", &[Format("int16u")]),
    ],
    ..TableDef::binary_rw("Canon::ColorData6")
};

/// Color data (MakerNotes tag 0x4001, count=1312,1313,1316)
pub static COLOR_DATA7: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    is_sub_dir: &[id(213)],
    tags: &[
        tag(0, "ColorDataVersion", &[
            DataMember("ColorDataVersion"),
            RawConv(|v, cx| cx.keep("ColorDataVersion", v)),
            PrintMap(&[(10, "10 (1DX/5DmkIII/6D/70D/100D/650D/700D/M/M2)"), (11, "11 (7DmkII/750D/760D/8000D)")]),
        ]),
        tag(63, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(67, "ColorTempAsShot", &[]),
        tag(68, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(72, "ColorTempAuto", &[]),
        tag(73, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(77, "ColorTempMeasured", &[]),
        tag(78, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(82, "ColorTempUnknown", &[Unknown]),
        tag(83, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(87, "ColorTempUnknown2", &[Unknown]),
        tag(88, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(92, "ColorTempUnknown3", &[Unknown]),
        tag(93, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(97, "ColorTempUnknown4", &[Unknown]),
        tag(98, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(102, "ColorTempUnknown5", &[Unknown]),
        tag(103, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(107, "ColorTempUnknown6", &[Unknown]),
        tag(108, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(112, "ColorTempUnknown7", &[Unknown]),
        tag(113, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(117, "ColorTempUnknown8", &[Unknown]),
        tag(118, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(122, "ColorTempUnknown9", &[Unknown]),
        tag(123, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(127, "ColorTempUnknown10", &[Unknown]),
        tag(128, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(132, "ColorTempDaylight", &[]),
        tag(133, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(137, "ColorTempShade", &[]),
        tag(138, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(142, "ColorTempCloudy", &[]),
        tag(143, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(147, "ColorTempTungsten", &[]),
        tag(148, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(152, "ColorTempFluorescent", &[]),
        tag(153, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(157, "ColorTempKelvin", &[]),
        tag(158, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(162, "ColorTempFlash", &[]),
        tag(163, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(167, "ColorTempUnknown11", &[Unknown]),
        tag(168, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(172, "ColorTempUnknown12", &[Unknown]),
        tag(173, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(177, "ColorTempUnknown13", &[Unknown]),
        tag(178, "WB_RGGBLevelsUnknown14", &[Unknown, Format("int16s[4]")]),
        tag(182, "ColorTempUnknown14", &[Unknown]),
        tag(183, "WB_RGGBLevelsUnknown15", &[Unknown, Format("int16s[4]")]),
        tag(187, "ColorTempUnknown15", &[Unknown]),
        tag(188, "WB_RGGBLevelsUnknown16", &[Unknown, Format("int16s[4]")]),
        tag(192, "ColorTempUnknown16", &[Unknown]),
        tag(193, "WB_RGGBLevelsUnknown17", &[Unknown, Format("int16s[4]")]),
        tag(197, "ColorTempUnknown17", &[Unknown]),
        tag(198, "WB_RGGBLevelsUnknown18", &[Unknown, Format("int16s[4]")]),
        tag(202, "ColorTempUnknown18", &[Unknown]),
        tag(203, "WB_RGGBLevelsUnknown19", &[Unknown, Format("int16s[4]")]),
        tag(207, "ColorTempUnknown19", &[Unknown]),
        tag(208, "WB_RGGBLevelsUnknown20", &[Unknown, Format("int16s[4]")]),
        tag(212, "ColorTempUnknown20", &[Unknown]),
        tag(213, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(276, "AverageBlackLevel", &[Format("int16u[4]")]),
        tag(408, "FlashOutput", &[
            ValueConv(|v, _| if v >= 255 { 255.into() } else { exp((v - 200) / 16 * LN_2) }),
            ValueConvInv(|v, _| if v == 255 { 255.into() } else { 200 + ln(v) * 16 / LN_2 }),
            PrintConv(flash_output_print),
            PrintConvInv(flash_output_print_inv),
        ]),
        tag(409, "FlashBatteryLevel", &[
            PrintConv(|v, _| if v.truthy() { sprintf!("%.2fV", v * 5 / 186) } else { "n/a".into() }),
            PrintConvInv(flash_battery_level_print_inv),
        ]),
        tag(429, "RawMeasuredRGGB", &[
            Condition(|cx| cx.get("ColorDataVersion") == 10),
            Format("int32u[4]"),
            ValueConv(|v, _| swap_words(v).into()),
            ValueConvInv(|v, _| swap_words(v).into()),
        ]),
        tag(504, "PerChannelBlackLevel", &[Condition(|cx| cx.get("ColorDataVersion") == 10), Format("int16u[4]")]),
        tag(508, "NormalWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 10),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(509, "SpecularWhiteLevel", &[Condition(|cx| cx.get("ColorDataVersion") == 10), Format("int16u")]),
        tag(510, "LinearityUpperMargin", &[Condition(|cx| cx.get("ColorDataVersion") == 10), Format("int16u")]),
        tag(619, "RawMeasuredRGGB", &[
            Condition(|cx| cx.get("ColorDataVersion") == 11),
            Format("int32u[4]"),
            ValueConv(|v, _| swap_words(v).into()),
            ValueConvInv(|v, _| swap_words(v).into()),
        ]),
        tag(728, "PerChannelBlackLevel", &[Condition(|cx| cx.get("ColorDataVersion") == 11), Format("int16u[4]")]),
        tag(732, "NormalWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 11),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(733, "SpecularWhiteLevel", &[Condition(|cx| cx.get("ColorDataVersion") == 11), Format("int16u")]),
        tag(734, "LinearityUpperMargin", &[Condition(|cx| cx.get("ColorDataVersion") == 11), Format("int16u")]),
    ],
    ..TableDef::binary_rw("Canon::ColorData7")
};

/// Color data (MakerNotes tag 0x4001, count=1560,etc)
pub static COLOR_DATA8: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    is_sub_dir: &[id(263)],
    tags: &[
        tag(0, "ColorDataVersion", &[
            DataMember("ColorDataVersion"),
            RawConv(|v, cx| cx.keep("ColorDataVersion", v)),
            PrintMap(&[
                (12, "12 (1DXmkII/5DS/5DSR)"),
                (13, "13 (80D/5DmkIV)"),
                (14, "14 (1300D/2000D/4000D)"),
                (15, "15 (6DmkII/77D/200D/800D,9000D)"),
            ]),
        ]),
        tag(63, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(67, "ColorTempAsShot", &[]),
        tag(68, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(72, "ColorTempAuto", &[]),
        tag(73, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(77, "ColorTempMeasured", &[]),
        tag(78, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(82, "ColorTempUnknown", &[Unknown]),
        tag(83, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(87, "ColorTempUnknown2", &[Unknown]),
        tag(88, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(92, "ColorTempUnknown3", &[Unknown]),
        tag(93, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(97, "ColorTempUnknown4", &[Unknown]),
        tag(98, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(102, "ColorTempUnknown5", &[Unknown]),
        tag(103, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(107, "ColorTempUnknown6", &[Unknown]),
        tag(108, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(112, "ColorTempUnknown7", &[Unknown]),
        tag(113, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(117, "ColorTempUnknown8", &[Unknown]),
        tag(118, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(122, "ColorTempUnknown9", &[Unknown]),
        tag(123, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(127, "ColorTempUnknown10", &[Unknown]),
        tag(128, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(132, "ColorTempUnknown11", &[Unknown]),
        tag(133, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(137, "ColorTempDaylight", &[]),
        tag(138, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(142, "ColorTempShade", &[]),
        tag(143, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(147, "ColorTempCloudy", &[]),
        tag(148, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(152, "ColorTempTungsten", &[]),
        tag(153, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(157, "ColorTempFluorescent", &[]),
        tag(158, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(162, "ColorTempKelvin", &[]),
        tag(163, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(167, "ColorTempFlash", &[]),
        tag(168, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(172, "ColorTempUnknown12", &[Unknown]),
        tag(173, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(177, "ColorTempUnknown13", &[Unknown]),
        tag(178, "WB_RGGBLevelsUnknown14", &[Unknown, Format("int16s[4]")]),
        tag(182, "ColorTempUnknown14", &[Unknown]),
        tag(183, "WB_RGGBLevelsUnknown15", &[Unknown, Format("int16s[4]")]),
        tag(187, "ColorTempUnknown15", &[Unknown]),
        tag(188, "WB_RGGBLevelsUnknown16", &[Unknown, Format("int16s[4]")]),
        tag(192, "ColorTempUnknown16", &[Unknown]),
        tag(193, "WB_RGGBLevelsUnknown17", &[Unknown, Format("int16s[4]")]),
        tag(197, "ColorTempUnknown17", &[Unknown]),
        tag(198, "WB_RGGBLevelsUnknown18", &[Unknown, Format("int16s[4]")]),
        tag(202, "ColorTempUnknown18", &[Unknown]),
        tag(203, "WB_RGGBLevelsUnknown19", &[Unknown, Format("int16s[4]")]),
        tag(207, "ColorTempUnknown19", &[Unknown]),
        tag(208, "WB_RGGBLevelsUnknown20", &[Unknown, Format("int16s[4]")]),
        tag(212, "ColorTempUnknown20", &[Unknown]),
        tag(213, "WB_RGGBLevelsUnknown21", &[Unknown, Format("int16s[4]")]),
        tag(217, "ColorTempUnknown21", &[Unknown]),
        tag(218, "WB_RGGBLevelsUnknown22", &[Unknown, Format("int16s[4]")]),
        tag(222, "ColorTempUnknown22", &[Unknown]),
        tag(223, "WB_RGGBLevelsUnknown23", &[Unknown, Format("int16s[4]")]),
        tag(227, "ColorTempUnknown23", &[Unknown]),
        tag(228, "WB_RGGBLevelsUnknown24", &[Unknown, Format("int16s[4]")]),
        tag(232, "ColorTempUnknown24", &[Unknown]),
        tag(233, "WB_RGGBLevelsUnknown25", &[Unknown, Format("int16s[4]")]),
        tag(237, "ColorTempUnknown25", &[Unknown]),
        tag(238, "WB_RGGBLevelsUnknown26", &[Unknown, Format("int16s[4]")]),
        tag(242, "ColorTempUnknown26", &[Unknown]),
        tag(243, "WB_RGGBLevelsUnknown27", &[Unknown, Format("int16s[4]")]),
        tag(247, "ColorTempUnknown27", &[Unknown]),
        tag(248, "WB_RGGBLevelsUnknown28", &[Unknown, Format("int16s[4]")]),
        tag(252, "ColorTempUnknown28", &[Unknown]),
        tag(253, "WB_RGGBLevelsUnknown29", &[Unknown, Format("int16s[4]")]),
        tag(257, "ColorTempUnknown29", &[Unknown]),
        tag(258, "WB_RGGBLevelsUnknown30", &[Unknown, Format("int16s[4]")]),
        tag(262, "ColorTempUnknown30", &[Unknown]),
        tag(263, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(326, "AverageBlackLevel", &[Format("int16u[4]")]),
        tag(556, "PerChannelBlackLevel", &[Condition(|cx| cx.get("ColorDataVersion") == 14), Format("int16u[4]")]),
        tag(560, "NormalWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") == 14),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(561, "SpecularWhiteLevel", &[Condition(|cx| cx.get("ColorDataVersion") == 14), Format("int16u")]),
        tag(562, "LinearityUpperMargin", &[Condition(|cx| cx.get("ColorDataVersion") == 14), Format("int16u")]),
        tag(778, "PerChannelBlackLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") < 14 || cx.get("ColorDataVersion") == 15),
            Format("int16u[4]"),
        ]),
        tag(782, "NormalWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") < 14 || cx.get("ColorDataVersion") == 15),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(783, "SpecularWhiteLevel", &[
            Condition(|cx| cx.get("ColorDataVersion") < 14 || cx.get("ColorDataVersion") == 15),
            Format("int16u"),
        ]),
        tag(784, "LinearityUpperMargin", &[
            Condition(|cx| cx.get("ColorDataVersion") < 14 || cx.get("ColorDataVersion") == 15),
            Format("int16u"),
        ]),
    ],
    ..TableDef::binary_rw("Canon::ColorData8")
};

/// Color data (MakerNotes tag 0x4001, count=1820,etc)
pub static COLOR_DATA9: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    is_sub_dir: &[id(266)],
    tags: &[
        tag(0, "ColorDataVersion", &[
            DataMember("ColorDataVersion"),
            RawConv(|v, cx| cx.keep("ColorDataVersion", v)),
            PrintMap(&[(16, "16 (M50)"), (17, "17 (R)"), (18, "18 (RP/250D)"), (19, "19 (90D/850D/M6mkII/M200)")]),
        ]),
        tag(71, "WB_RGGBLevelsAsShot", &[Format("int16s[4]")]),
        tag(75, "ColorTempAsShot", &[]),
        tag(76, "WB_RGGBLevelsAuto", &[Format("int16s[4]")]),
        tag(80, "ColorTempAuto", &[]),
        tag(81, "WB_RGGBLevelsMeasured", &[Format("int16s[4]")]),
        tag(85, "ColorTempMeasured", &[]),
        tag(86, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16s[4]")]),
        tag(90, "ColorTempUnknown", &[Unknown]),
        tag(91, "WB_RGGBLevelsUnknown2", &[Unknown, Format("int16s[4]")]),
        tag(95, "ColorTempUnknown2", &[Unknown]),
        tag(96, "WB_RGGBLevelsUnknown3", &[Unknown, Format("int16s[4]")]),
        tag(100, "ColorTempUnknown3", &[Unknown]),
        tag(101, "WB_RGGBLevelsUnknown4", &[Unknown, Format("int16s[4]")]),
        tag(105, "ColorTempUnknown4", &[Unknown]),
        tag(106, "WB_RGGBLevelsUnknown5", &[Unknown, Format("int16s[4]")]),
        tag(110, "ColorTempUnknown5", &[Unknown]),
        tag(111, "WB_RGGBLevelsUnknown6", &[Unknown, Format("int16s[4]")]),
        tag(115, "ColorTempUnknown6", &[Unknown]),
        tag(116, "WB_RGGBLevelsUnknown7", &[Unknown, Format("int16s[4]")]),
        tag(120, "ColorTempUnknown7", &[Unknown]),
        tag(121, "WB_RGGBLevelsUnknown8", &[Unknown, Format("int16s[4]")]),
        tag(125, "ColorTempUnknown8", &[Unknown]),
        tag(126, "WB_RGGBLevelsUnknown9", &[Unknown, Format("int16s[4]")]),
        tag(130, "ColorTempUnknown9", &[Unknown]),
        tag(131, "WB_RGGBLevelsUnknown10", &[Unknown, Format("int16s[4]")]),
        tag(135, "ColorTempUnknown10", &[Unknown]),
        tag(136, "WB_RGGBLevelsDaylight", &[Format("int16s[4]")]),
        tag(140, "ColorTempDaylight", &[]),
        tag(141, "WB_RGGBLevelsShade", &[Format("int16s[4]")]),
        tag(145, "ColorTempShade", &[]),
        tag(146, "WB_RGGBLevelsCloudy", &[Format("int16s[4]")]),
        tag(150, "ColorTempCloudy", &[]),
        tag(151, "WB_RGGBLevelsTungsten", &[Format("int16s[4]")]),
        tag(155, "ColorTempTungsten", &[]),
        tag(156, "WB_RGGBLevelsFluorescent", &[Format("int16s[4]")]),
        tag(160, "ColorTempFluorescent", &[]),
        tag(161, "WB_RGGBLevelsKelvin", &[Format("int16s[4]")]),
        tag(165, "ColorTempKelvin", &[]),
        tag(166, "WB_RGGBLevelsFlash", &[Format("int16s[4]")]),
        tag(170, "ColorTempFlash", &[]),
        tag(171, "WB_RGGBLevelsUnknown11", &[Unknown, Format("int16s[4]")]),
        tag(175, "ColorTempUnknown11", &[Unknown]),
        tag(176, "WB_RGGBLevelsUnknown12", &[Unknown, Format("int16s[4]")]),
        tag(180, "ColorTempUnknown12", &[Unknown]),
        tag(181, "WB_RGGBLevelsUnknown13", &[Unknown, Format("int16s[4]")]),
        tag(185, "ColorTempUnknown13", &[Unknown]),
        tag(186, "WB_RGGBLevelsUnknown14", &[Unknown, Format("int16s[4]")]),
        tag(190, "ColorTempUnknown14", &[Unknown]),
        tag(191, "WB_RGGBLevelsUnknown15", &[Unknown, Format("int16s[4]")]),
        tag(195, "ColorTempUnknown15", &[Unknown]),
        tag(196, "WB_RGGBLevelsUnknown16", &[Unknown, Format("int16s[4]")]),
        tag(200, "ColorTempUnknown16", &[Unknown]),
        tag(201, "WB_RGGBLevelsUnknown17", &[Unknown, Format("int16s[4]")]),
        tag(205, "ColorTempUnknown17", &[Unknown]),
        tag(206, "WB_RGGBLevelsUnknown18", &[Unknown, Format("int16s[4]")]),
        tag(210, "ColorTempUnknown18", &[Unknown]),
        tag(211, "WB_RGGBLevelsUnknown19", &[Unknown, Format("int16s[4]")]),
        tag(215, "ColorTempUnknown19", &[Unknown]),
        tag(216, "WB_RGGBLevelsUnknown20", &[Unknown, Format("int16s[4]")]),
        tag(220, "ColorTempUnknown20", &[Unknown]),
        tag(221, "WB_RGGBLevelsUnknown21", &[Unknown, Format("int16s[4]")]),
        tag(225, "ColorTempUnknown21", &[Unknown]),
        tag(226, "WB_RGGBLevelsUnknown22", &[Unknown, Format("int16s[4]")]),
        tag(230, "ColorTempUnknown22", &[Unknown]),
        tag(231, "WB_RGGBLevelsUnknown23", &[Unknown, Format("int16s[4]")]),
        tag(235, "ColorTempUnknown23", &[Unknown]),
        tag(236, "WB_RGGBLevelsUnknown24", &[Unknown, Format("int16s[4]")]),
        tag(240, "ColorTempUnknown24", &[Unknown]),
        tag(241, "WB_RGGBLevelsUnknown25", &[Unknown, Format("int16s[4]")]),
        tag(245, "ColorTempUnknown25", &[Unknown]),
        tag(246, "WB_RGGBLevelsUnknown26", &[Unknown, Format("int16s[4]")]),
        tag(250, "ColorTempUnknown26", &[Unknown]),
        tag(251, "WB_RGGBLevelsUnknown27", &[Unknown, Format("int16s[4]")]),
        tag(255, "ColorTempUnknown27", &[Unknown]),
        tag(256, "WB_RGGBLevelsUnknown28", &[Unknown, Format("int16s[4]")]),
        tag(260, "ColorTempUnknown28", &[Unknown]),
        tag(261, "WB_RGGBLevelsUnknown29", &[Unknown, Format("int16s[4]")]),
        tag(265, "ColorTempUnknown29", &[Unknown]),
        tag(266, "ColorCalib", &[Unknown, Format("undef[120]"), SubTable(&COLOR_CALIB)]),
        tag(329, "PerChannelBlackLevel", &[Format("int16u[4]")]),
        tag(796, "NormalWhiteLevel", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(797, "SpecularWhiteLevel", &[Format("int16u")]),
        tag(798, "LinearityUpperMargin", &[Format("int16u")]),
    ],
    ..TableDef::binary_rw("Canon::ColorData9")
};

/// Unknown color data (MakerNotes tag 0x4001)
pub static COLOR_DATA_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    first_entry: Some(0),
    tags: &[tag(0, "ColorDataVersion", &[])],
    ..TableDef::binary("Canon::ColorDataUnknown")
};

/// Color information (MakerNotes tag 0x4003)
pub static COLOR_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "Saturation", &[Condition(|cx| cx.model().contains("EOS-1D")), PrintLookup(&SATURATION)]),
        tag(2, "ColorTone", &[PrintLookup(&SATURATION)]),
        tag(3, "ColorSpace", &[RawConv(|v, _| when(v.truthy(), v)), PrintMap(&[(1, "sRGB"), (2, "Adobe RGB")])]),
    ],
    ..TableDef::binary_rw("Canon::ColorInfo")
};

/// Canon composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Camera"],
    tags: &[
        key("ConditionalFEC", "", &[
            Description("Flash Exposure Compensation"),
            Require(&[(0, "FlashExposureComp"), (1, "FlashBits")]),
            RawConv(|v, cx| when(cx.val[1].truthy(), v)),
            ValueConv(|_, cx| cx.val[0].clone()),
            PrintConv(|_, cx| cx.prt[0].clone()),
        ]),
        key("DigitalZoom", "", &[
            Require(&[(0, "Canon:ZoomSourceWidth"), (1, "Canon:ZoomTargetWidth"), (2, "Canon:DigitalZoom")]),
            RawConv(|_, cx| {
                let val = cx.val.map(to_float);
                if !(val[2].truthy() && val[2] == 3 && val[0].truthy() && val[1].truthy()) {
                    return Undef;
                }
                &val[1] / &val[0]
            }),
            PrintConv(|v, _| sprintf!("%.2fx", v)),
        ]),
        key("DriveMode", "", &[
            Require(&[(0, "ContinuousDrive"), (1, "SelfTimer")]),
            ValueConv(|_, cx| {
                if cx.val[0].truthy() {
                    0.into()
                } else {
                    Value::from(if cx.val[1].truthy() { 1 } else { 2 })
                }
            }),
            PrintMap(&[(0, "Continuous Shooting"), (1, "Self-timer Operation"), (2, "Single-frame Shooting")]),
        ]),
        key("FileNumber", "", &[
            Group2("Image"),
            Require(&[(0, "DirectoryIndex"), (1, "FileIndex")]),
            IsWritable,
            WriteCheck(|v, _| unless(re!(r"\d+-\d+").is_match(v), "Invalid format")),
            DelCheck(|_, _| "Can't delete".into()),
            WriteAlso(&[
                ("DirectoryIndex", |v, _| {
                    let c = re!(r"(\d+)-(\d+)").captures(v).unwrap_or_default();
                    c[1].clone()
                }),
                ("FileIndex", |v, _| {
                    let c = re!(r"(\d+)-(\d+)").captures(v).unwrap_or_default();
                    c[2].clone()
                }),
            ]),
            ValueConv(|_, cx| {
                if cx.val[1] == 10000 {
                    cx.val[1] = 1.into();
                    cx.val[0] = &cx.val[0] + 1;
                }
                sprintf!("%.3d%.4d", cx.val)
            }),
            PrintConv(|v, _| re!(r"(\d+)(\d{4})").replace(v, "$1-$2")),
        ]),
        key("FlashType", "", &[
            Require(&[(0, "FlashBits")]),
            RawConv(|v, cx| when(cx.val[0].truthy(), v)),
            ValueConv(|_, cx| Value::from(if (&cx.val[0] & 1 << 14).truthy() { 1 } else { 0 })),
            PrintMap(&[(0, "Built-In Flash"), (1, "External")]),
        ]),
        key("ISO", "", &[
            Priority(-1),
            Desire(&[(0, "Canon:CameraISO"), (1, "Canon:BaseISO"), (2, "Canon:AutoISO")]),
            ValueConv(|_, cx| {
                if cx.val[0].truthy() && re!(r"^\d+$").is_match(&cx.val[0]) {
                    return cx.val[0].clone();
                }
                if !(cx.val[1].truthy() && cx.val[2].truthy()) {
                    return Undef;
                }
                &cx.val[1] * &cx.val[2] / 100
            }),
            PrintConv(|v, _| sprintf!("%.0f", v)),
        ]),
        key("Lens", "", &[
            Require(&[(0, "Canon:MinFocalLength"), (1, "Canon:MaxFocalLength")]),
            ValueConv(|_, cx| cx.val[0].clone()),
            PrintConv(|_, cx| print_focal_range(&cx.val[0], &cx.val[1], &cx.val[2]).into()),
        ]),
        key("Lens35efl", "", &[
            Description("Lens"),
            Require(&[(0, "Canon:MinFocalLength"), (1, "Canon:MaxFocalLength"), (3, "Lens")]),
            Desire(&[(2, "ScaleFactor35efl")]),
            ValueConv(|_, cx| &cx.val[3] * (if cx.val[2].truthy() { cx.val[2].clone() } else { 1.into() })),
            PrintConv(|_, cx| {
                if !cx.val[2].truthy() {
                    return cx.prt[3].clone();
                }
                cat![cx.prt[3], " (35 mm equivalent: ", print_focal_range(&cx.val[0], &cx.val[1], &cx.val[2]), ")"]
            }),
        ]),
        key("OriginalDecisionData", "", &[
            Protected(1),
            Require(&[(0, "OriginalDecisionDataOffset")]),
            IsWritable,
            WriteGroup("MakerNotes"),
            RawConv(|_, cx| read_odd(cx.et, &cx.val[0]).map_or(Undef, binary)),
        ]),
        key("RedEyeReduction", "", &[
            Require(&[(0, "CanonFlashMode"), (1, "FlashBits")]),
            RawConv(|v, cx| when(cx.val[1].truthy(), v)),
            ValueConv(
                |_, cx| Value::from(if cx.val[0] == 3 || cx.val[0] == 4 || cx.val[0] == 6 { 1 } else { 0 }),
            ),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        key("ShootingMode", "", &[
            Require(&[(0, "CanonExposureMode"), (1, "EasyMode")]),
            Desire(&[(2, "BulbDuration")]),
            ValueConv(|_, cx| {
                if cx.val[0].truthy() {
                    if cx.val[0] == "4" && cx.val[2].truthy() { 7.into() } else { cx.val[0].clone() }
                } else {
                    &cx.val[1] + 10
                }
            }),
            PrintConv(|v, cx| {
                if v == "7" {
                    "Bulb".into()
                } else if cx.val[0].truthy() {
                    cx.prt[0].clone()
                } else {
                    cx.prt[1].clone()
                }
            }),
        ]),
        key("ShutterCurtainHack", "", &[
            Description("Shutter Curtain Sync"),
            Require(&[(1, "FlashBits")]),
            Desire(&[(0, "ShutterCurtainSync")]),
            RawConv(|v, cx| when(cx.val[1].truthy(), v)),
            ValueConv(|_, cx| if cx.val[0].is_defined() { cx.val[0].clone() } else { 0.into() }),
            PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")]),
        ]),
        key("WB_RGGBLevels", "", &[
            Require(&[(0, "Canon:WhiteBalance")]),
            Desire(&[
                (1, "WB_RGGBLevelsAsShot"),
                (2, "WB_RGGBLevelsAuto"),
                (3, "WB_RGGBLevelsDaylight"),
                (4, "WB_RGGBLevelsCloudy"),
                (5, "WB_RGGBLevelsTungsten"),
                (6, "WB_RGGBLevelsFluorescent"),
                (7, "WB_RGGBLevelsFlash"),
                (8, "WB_RGGBLevelsCustom"),
                (10, "WB_RGGBLevelsShade"),
                (11, "WB_RGGBLevelsKelvin"),
            ]),
            ValueConv(|_, cx| {
                if cx.val[1].truthy() {
                    cx.val[1].clone()
                } else {
                    cx.val.at(&(cx.val[0].truthy_or(0) + 2), "array element").clone()
                }
            }),
        ]),
    ],
    ..TableDef::new("Canon::Composite")
};

/// Contrast information (MakerNotes tag 0x27)
pub static CONTRAST_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    tags: &[tag(4, "IntelligentContrast", &[
        PrintHex,
        PrintLookup(&Lookup {
            numbers: &[(0, "Off"), (8, "On"), (0xffff, "n/a")],
            other: Some(intelligent_contrast),
            ..Lookup::EMPTY
        }),
    ])],
    ..TableDef::binary_rw("Canon::ContrastInfo")
};

/// Cropping information (MakerNotes tag 0x98)
pub static CROP_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "CropLeftMargin", &[]),
        tag(1, "CropRightMargin", &[]),
        tag(2, "CropTopMargin", &[]),
        tag(3, "CropBottomMargin", &[]),
    ],
    ..TableDef::binary_rw("Canon::CropInfo")
};

/// Canon Timed MetaData.
pub static EXIF_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Image"],
    process: Some(process_exif_info),
    tags: &[
        tag(0x8769, "ExifIFD", &[SubDirectory(&SubDir { process: Some(process_exif), ..SubDir::of(&exif::MAIN) })]),
        tag(0x927c, "MakerNoteCanon", &[
            MakerNotes,
            SubDirectory(&SubDir { process: Some(process_exif), ..SubDir::of(&MAIN) }),
        ]),
    ],
    ..TableDef::new("Canon::ExifInfo")
};

/// Timed exposure information.
pub static EXPOSURE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Image"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(0, "FNumber", &[Format("rational32u"), PrintConv(|v, _| print_f_number(v))]),
        tag(1, "ExposureTime", &[Format("rational32u"), PrintConv(|v, _| print_exposure_time(v))]),
        tag(2, "ISO", &[Format("int32u"), ValueConv(|v, _| v & 0x7fffffff)]),
    ],
    ..TableDef::binary("Canon::ExposureInfo")
};

/// Face detect information (MakerNotes tag 0x24)
pub static FACE_DETECT1: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(2)],
    tags: &[
        tag(2, "FacesDetected", &[DataMember("FacesDetected"), RawConv(|v, cx| cx.keep("FacesDetected", v))]),
        tag(3, "FaceDetectFrameSize", &[Format("int16u[2]")]),
        tag(8, "Face1Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 1, v))]),
        tag(10, "Face2Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 2, v))]),
        tag(12, "Face3Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 3, v))]),
        tag(14, "Face4Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 4, v))]),
        tag(16, "Face5Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 5, v))]),
        tag(18, "Face6Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 6, v))]),
        tag(20, "Face7Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 7, v))]),
        tag(22, "Face8Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 8, v))]),
        tag(24, "Face9Position", &[Format("int16s[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 9, v))]),
    ],
    ..TableDef::binary_rw("Canon::FaceDetect1")
};

/// More face detect information (MakerNotes tag 0x25)
pub static FACE_DETECT2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(1, "FaceWidth", &[]), tag(2, "FacesDetected", &[])],
    ..TableDef::binary_rw("Canon::FaceDetect2")
};

/// Yet more face detect information (MakerNotes tag 0x2f)
pub static FACE_DETECT3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(1),
    tags: &[tag(3, "FacesDetected", &[])],
    ..TableDef::binary_rw("Canon::FaceDetect3")
};

/// File number information (MakerNotes tag 0x93)
pub static FILE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    data_members: &[id(20), id(61)],
    tags: &[
        choice(id(1), &[
            info("FileNumber", &[
                Condition(|cx| re!(r"\b(20D|350D|REBEL XT|Kiss Digital N)\b").is_match(cx.model())),
                Format("int32u"),
                ValueConv(|v, _| ((v & 0xffc0) >> 6) * 10000 + (v >> 16 & 0xff) + ((v & 0x3f) << 8)),
                ValueConvInv(|v, _| {
                    let d = int(v / 10000);
                    let f = v - &d * 10000;
                    (d << 6 & 0xffc0) + ((&f & 0xff) << 16) + (&f >> 8 & 0x3f)
                }),
                PrintConv(|v, _| re!(r"(\d+)(\d{4})").replace(v, "$1-$2")),
                PrintConvInv(|v, _| re!("-").replace_all(v, "")),
            ]),
            info("FileNumber", &[
                Condition(|cx| re!(r"\b(30D|400D|REBEL XTi|Kiss Digital X|K236)\b").is_match(cx.model())),
                Format("int32u"),
                ValueConv(file_number),
                ValueConvInv(|v, _| {
                    let d = int(v / 10000);
                    let f = v - &d * 10000;
                    (d << 10) + (&f >> 4 & 0x3ff) + ((&f & 0x0f) << 20)
                }),
                PrintConv(|v, _| re!(r"(\d+)(\d{4})").replace(v, "$1-$2")),
                PrintConvInv(|v, _| re!("-").replace_all(v, "")),
            ]),
            info("ShutterCount", &[Condition(|_| byte_order() == "MM"), Format("int32u")]),
            info("ShutterCount", &[
                Condition(|cx| re!(r"\b1Ds? Mark II\b").is_match(cx.model())),
                Format("int32u"),
                ValueConv(|v, _| v >> 16 | (v & 0xffff) << 16),
                ValueConvInv(|v, _| v >> 16 | (v & 0xffff) << 16),
            ]),
        ]),
        tag(3, "BracketMode", &[PrintMap(&[(0, "Off"), (1, "AEB"), (2, "FEB"), (3, "ISO"), (4, "WB")])]),
        tag(4, "BracketValue", &[]),
        tag(5, "BracketShotNumber", &[]),
        tag(6, "RawJpgQuality", &[RawConv(|v, _| unless(v <= 0, v)), PrintMap(CANON_QUALITY)]),
        tag(7, "RawJpgSize", &[RawConv(|v, _| unless(v < 0, v)), PrintMap(CANON_IMAGE_SIZE)]),
        tag(8, "LongExposureNoiseReduction2", &[
            RawConv(|v, _| unless(v < 0, v)),
            PrintMap(&[(0, "Off"), (1, "On (1D)"), (3, "On"), (4, "Auto")]),
        ]),
        tag(9, "WBBracketMode", &[PrintMap(&[(0, "Off"), (1, "On (shift AB)"), (2, "On (shift GM)")])]),
        tag(12, "WBBracketValueAB", &[]),
        tag(13, "WBBracketValueGM", &[]),
        tag(14, "FilterEffect", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(15, "ToningEffect", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        choice(id(16), &[
            info("MacroMagnification", &[
                Condition(|cx| {
                    cx.get("LensType").truthy()
                        && cx.get("LensType") == 124
                        && !re!(r"\b(40D|450D|REBEL XSi|Kiss X2)\b").is_match(cx.model())
                }),
                ValueConv(|v, _| exp((75 - v) * LN_2 * 3 / 40)),
                ValueConvInv(|v, _| if v > 0 { 75 - ln(v) / LN_2 * 40 / 3 } else { Undef }),
                PrintConv(|v, _| sprintf!("%.1fx", v)),
                PrintConvInv(|v, _| re!(r"\s*x").replace(v, "")),
            ]),
            info("ExitPupilCode", &[Condition(|cx| {
                re!(r"\bEOS R(\d|P\b|a\b|\b)").is_match(cx.model()) && cx.get("LensType").truthy_or(0) == 61182
            })]),
        ]),
        tag(19, "LiveViewShooting", &[PrintMap(OFF_ON)]),
        tag(20, "FocusDistanceUpper", &[
            Format("int16u"),
            DataMember("FocusDistanceUpper2"),
            RawConv(|v, cx| {
                cx.set("FocusDistanceUpper2", v);
                when(v.truthy(), v)
            }),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(21, "FocusDistanceLower", &[
            Condition(|cx| cx.get("FocusDistanceUpper2").truthy()),
            Format("int16u"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(23, "ShutterMode", &[PrintMap(&[(0, "Mechanical"), (1, "Electronic First Curtain"), (2, "Electronic")])]),
        tag(25, "FlashExposureLock", &[PrintMap(OFF_ON)]),
        tag(26, "Extender", &[
            Condition(|cx| re!(r"\bEOS R(P|\d+)?(m\d)?\b").is_match(cx.model())),
            PrintMap(&[(-1, "None"), (5, "Extender RF1.4x"), (6, "Extender RF2x")]),
        ]),
        tag(32, "AntiFlicker", &[PrintMap(OFF_ON)]),
        tag(61, "RFLensType", &[
            Format("int16u"),
            RawConv(|v, cx| cx.keep("RFLensType", v)),
            PrintMap(&[
                (0, "n/a"),
                (257, "Canon RF 50mm F1.2L USM"),
                (258, "Canon RF 24-105mm F4L IS USM"),
                (259, "Canon RF 28-70mm F2L USM"),
                (260, "Canon RF 35mm F1.8 MACRO IS STM"),
                (261, "Canon RF 85mm F1.2L USM"),
                (262, "Canon RF 85mm F1.2L USM DS"),
                (263, "Canon RF 24-70mm F2.8L IS USM"),
                (264, "Canon RF 15-35mm F2.8L IS USM"),
                (265, "Canon RF 24-240mm F4-6.3 IS USM"),
                (266, "Canon RF 70-200mm F2.8L IS USM"),
                (267, "Canon RF 85mm F2 MACRO IS STM"),
                (268, "Canon RF 600mm F11 IS STM"),
                (269, "Canon RF 600mm F11 IS STM + RF1.4x"),
                (270, "Canon RF 600mm F11 IS STM + RF2x"),
                (271, "Canon RF 800mm F11 IS STM"),
                (272, "Canon RF 800mm F11 IS STM + RF1.4x"),
                (273, "Canon RF 800mm F11 IS STM + RF2x"),
                (274, "Canon RF 24-105mm F4-7.1 IS STM"),
                (275, "Canon RF 100-500mm F4.5-7.1L IS USM"),
                (276, "Canon RF 100-500mm F4.5-7.1L IS USM + RF1.4x"),
                (277, "Canon RF 100-500mm F4.5-7.1L IS USM + RF2x"),
                (278, "Canon RF 70-200mm F4L IS USM"),
                (279, "Canon RF 100mm F2.8L MACRO IS USM"),
                (280, "Canon RF 50mm F1.8 STM"),
                (281, "Canon RF 14-35mm F4L IS USM"),
                (282, "Canon RF-S 18-45mm F4.5-6.3 IS STM"),
                (283, "Canon RF 100-400mm F5.6-8 IS USM"),
                (284, "Canon RF 100-400mm F5.6-8 IS USM + RF1.4x"),
                (285, "Canon RF 100-400mm F5.6-8 IS USM + RF2x"),
                (286, "Canon RF-S 18-150mm F3.5-6.3 IS STM"),
                (287, "Canon RF 24mm F1.8 MACRO IS STM"),
                (288, "Canon RF 16mm F2.8 STM"),
                (289, "Canon RF 400mm F2.8L IS USM"),
                (290, "Canon RF 400mm F2.8L IS USM + RF1.4x"),
                (291, "Canon RF 400mm F2.8L IS USM + RF2x"),
                (292, "Canon RF 600mm F4L IS USM"),
                (293, "Canon RF 600mm F4L IS USM + RF1.4x"),
                (294, "Canon RF 600mm F4L IS USM + RF2x"),
                (295, "Canon RF 800mm F5.6L IS USM"),
                (296, "Canon RF 800mm F5.6L IS USM + RF1.4x"),
                (297, "Canon RF 800mm F5.6L IS USM + RF2x"),
                (298, "Canon RF 1200mm F8L IS USM"),
                (299, "Canon RF 1200mm F8L IS USM + RF1.4x"),
                (300, "Canon RF 1200mm F8L IS USM + RF2x"),
                (301, "Canon RF 5.2mm F2.8L Dual Fisheye 3D VR"),
                (302, "Canon RF 15-30mm F4.5-6.3 IS STM"),
                (303, "Canon RF 135mm F1.8 L IS USM"),
                (304, "Canon RF 24-50mm F4.5-6.3 IS STM"),
                (305, "Canon RF-S 55-210mm F5-7.1 IS STM"),
                (306, "Canon RF 100-300mm F2.8L IS USM"),
                (307, "Canon RF 100-300mm F2.8L IS USM + RF1.4x"),
                (308, "Canon RF 100-300mm F2.8L IS USM + RF2x"),
                (309, "Canon RF 200-800mm F6.3-9 IS USM"),
                (310, "Canon RF 200-800mm F6.3-9 IS USM + RF1.4x"),
                (311, "Canon RF 200-800mm F6.3-9 IS USM + RF2x"),
                (312, "Canon RF 10-20mm F4 L IS STM"),
                (313, "Canon RF 28mm F2.8 STM"),
                (314, "Canon RF 24-105mm F2.8 L IS USM Z"),
                (315, "Canon RF-S 10-18mm F4.5-6.3 IS STM"),
                (316, "Canon RF 35mm F1.4 L VCM"),
                (317, "Canon RF-S 3.9mm F3.5 STM DUAL FISHEYE"),
                (318, "Canon RF 28-70mm F2.8 IS STM"),
                (319, "Canon RF 70-200mm F2.8 L IS USM Z"),
                (320, "Canon RF 70-200mm F2.8 L IS USM Z + RF1.4x"),
                (321, "Canon RF 70-200mm F2.8 L IS USM Z + RF2x"),
                (323, "Canon RF 16-28mm F2.8 IS STM"),
                (324, "Canon RF-S 14-30mm F4-6.3 IS STM PZ"),
                (325, "Canon RF 50mm F1.4 L VCM"),
                (326, "Canon RF 24mm F1.4 L VCM"),
                (327, "Canon RF 20mm F1.4 L VCM"),
                (328, "Canon RF 85mm F1.4 L VCM"),
                (329, "Canon RF 20-50mm F4 L IS USM PZ"),
                (330, "Canon RF 45mm F1.2 STM"),
                (331, "Canon RF 7-14mm F2.8-3.5 L FISHEYE STM"),
                (332, "Canon RF 14mm F1.4 L VCM"),
            ]),
        ]),
        tag(87, "CameraTemperature2", &[
            Condition(|cx| re!(r"\bEOS (R1|R5m2)$").is_match(cx.model())),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(88, "CameraTemperature3", &[
            Condition(|cx| re!(r"\bEOS (R1|R5m2)$").is_match(cx.model())),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Canon::FileInfo")
};

pub static FILTER_CONV: Lookup = Lookup {
    numbers: &[(-1, "Off")],
    other: Some(|v, _, _| cat!["On (", v, ")"]),
    ..Lookup::EMPTY
};

/// Creative filter information (MakerNotes tag 0x4024)
pub static FILTER_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_filters),
    tags: &[
        tag(0x0101, "GrainyBWFilter", &[Description("Grainy B/W Filter"), PrintLookup(&FILTER_CONV)]),
        tag(0x0201, "SoftFocusFilter", &[PrintLookup(&FILTER_CONV)]),
        tag(0x0301, "ToyCameraFilter", &[PrintLookup(&FILTER_CONV)]),
        tag(0x0401, "MiniatureFilter", &[PrintLookup(&FILTER_CONV)]),
        tag(0x0402, "MiniatureFilterOrientation", &[PrintMap(&[(0, "Horizontal"), (1, "Vertical")])]),
        tag(0x0403, "MiniatureFilterPosition", &[]),
        tag(0x0404, "MiniatureFilterParameter", &[]),
        tag(0x0501, "FisheyeFilter", &[PrintLookup(&FILTER_CONV)]),
        tag(0x0601, "PaintingFilter", &[PrintLookup(&FILTER_CONV)]),
        tag(0x0701, "WatercolorFilter", &[PrintLookup(&FILTER_CONV)]),
    ],
    ..TableDef::new("Canon::FilterInfo")
};

/// Firmware information (MakerNotes tag 0x4027). Element 0 is the size in bytes and elements 1 and 2 change with the
/// camera firmware.
pub static FIRMWARE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "InternalFirmwareVersion", &[
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| sprintf!("%d.%d.%d", v >> 16 & 0xff, v >> 8 & 0xff, v & 0xff)),
            ValueConvInv(|v, _| {
                let v = v.split(".");
                &v[0] << 16 | &v[1] << 8 | &v[2]
            }),
        ]),
        tag(2, "MPUVersion", &[
            RawConv(|v, _| {
                let v = v >> 24;
                when(v.truthy(), v)
            }),
            ValueConv(|v, _| sprintf!("%x", v)),
            ValueConvInv(|v, _| hex(v)),
        ]),
        tag(5, "LensFirmwareVersion", &[
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| sprintf!("%d.%d.%d", v >> 16 & 0xff, v >> 8 & 0xff, v & 0xff)),
            ValueConvInv(|v, _| {
                let v = v.split(".");
                &v[0] << 16 | &v[1] << 8 | &v[2]
            }),
        ]),
    ],
    ..TableDef::binary_rw("Canon::FirmwareInfo")
};

/// Flags information (MakerNotes tag 0xb0)
pub static FLAGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    tags: &[tag(1, "ModifiedParamFlag", &[])],
    ..TableDef::binary_rw("Canon::Flags")
};

/// Timed focal length information.
pub static FOCAL_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Image"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[tag(0, "FocalLength", &[Format("rational32u"), PrintConv(|v, _| sprintf!("%.1f mm", v))])],
    ..TableDef::binary("Canon::FocalInfo")
};

/// Focal length information (MakerNotes tag 0x02)
pub static FOCAL_LENGTH: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "FocalType", &[RawConv(|v, _| when(v.truthy(), v)), PrintMap(&[(1, "Fixed"), (2, "Zoom")])]),
        tag(1, "FocalLength", &[
            Priority(0),
            RawConv(|v, _| when(v.truthy(), v)),
            RawConvInv(|v, cx| {
                let mut focal_units = cx.get("FocalUnits");
                if !focal_units.truthy() {
                    focal_units = 1.into();
                    cx.warn("FocalUnits not available for FocalLength conversion (1 assumed)");
                }
                v * focal_units
            }),
            ValueConv(|v, cx| v / cx.get("FocalUnits").truthy_or(1)),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        choice(id(2), &[
            info("FocalPlaneXSize", &[
                Condition(|cx| {
                    !cx.model().contains("EOS")
                        || re!(r"\b(1DS?|5D|D30|D60|10D|20D|30D|K236)$").is_match(cx.model())
                        || re!(r"\b((300D|350D|400D) DIGITAL|REBEL( XTi?)?|Kiss Digital( [NX])?)$").is_match(cx.model())
                }),
                RawConv(|v, _| unless(v < 40, v)),
                ValueConv(|v, _| v * 25.4 / 1000),
                ValueConvInv(|v, _| int(v * 1000 / 25.4 + 0.5)),
                PrintConv(|v, _| sprintf!("%.2f mm", v)),
                PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
            ]),
            info("FocalPlaneXUnknown", &[Unknown]),
        ]),
        choice(id(3), &[
            info("FocalPlaneYSize", &[
                Condition(|cx| {
                    !cx.model().contains("EOS")
                        || re!(r"\b(1DS?|5D|D30|D60|10D|20D|30D|K236)$").is_match(cx.model())
                        || re!(r"\b((300D|350D|400D) DIGITAL|REBEL( XTi?)?|Kiss Digital( [NX])?)$").is_match(cx.model())
                }),
                RawConv(|v, _| unless(v < 40, v)),
                ValueConv(|v, _| v * 25.4 / 1000),
                ValueConvInv(|v, _| int(v * 1000 / 25.4 + 0.5)),
                PrintConv(|v, _| sprintf!("%.2f mm", v)),
                PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
            ]),
            info("FocalPlaneYUnknown", &[Unknown]),
        ]),
    ],
    ..TableDef::binary_rw("Canon::FocalLength")
};

/// Github380.
pub static FOCUS_BRACKETING_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "FocusBracketing", &[PrintMap(OFF_ON)]),
        tag(2, "FocusBracketingImageCount", &[]),
        tag(3, "FocusBracketingFocusIncrement", &[]),
        tag(4, "FocusBracketingExposureSmoothing", &[PrintMap(OFF_ON)]),
        tag(5, "FocusBracketingDepthComposite", &[PrintMap(OFF_ON)]),
        tag(6, "FocusBracketingCropDepthComposite", &[PrintMap(OFF_ON)]),
        tag(7, "FocusBracketingFlashInterval", &[]),
    ],
    ..TableDef::binary_rw("Canon::FocusBracketingInfo")
};

/// HDR information (MakerNotes tag 0x4025)
pub static HDR_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "HDR", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "On")])]),
        tag(2, "HDREffect", &[PrintMap(&[
            (0, "Natural"),
            (1, "Art (standard)"),
            (2, "Art (vivid)"),
            (3, "Art (bold)"),
            (4, "Art (embossed)"),
        ])]),
    ],
    ..TableDef::binary_rw("Canon::HDRInfo")
};

/// 'IAD1' atom information.
pub static IAD1: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[tag(2, "ImageDimensions", &[Format("int16u[2]"), PrintConv(|v, _| v.tr(" ", "x", ""))])],
    ..TableDef::binary("Canon::IAD1")
};

pub static LENS_CORRECTION_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensCorrectionPoints", &[]),
        tag(3, "PeripheralIlluminationCurve", &[FormatOf("int16u", |cx| cx.val[0].clone())]),
        tag(27, "LensCorrectionPositions", &[FormatOf("int16u", |cx| &cx.val[0] - 1)]),
        tag(49, "LensCorrectionCurve1", &[FormatOf("int16u", |cx| cx.val[0].clone())]),
        tag(72, "LensCorrectionCurve2", &[FormatOf("int16u", |cx| cx.val[0].clone())]),
        tag(118, "LensCorrectionCurve3", &[FormatOf("int16u", |cx| cx.val[0].clone())]),
    ],
    ..TableDef::binary("Canon::LensCorrectionInfo")
};

/// Lens information (MakerNotes tag 0x4019)
pub static LENS_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "LensSerialNumber", &[
            Priority(0),
            Format("undef[5]"),
            Hook(lens_info_layout),
            RawConv(|v, _| unless(v.starts_with("\0\0\0\0"), v)),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(lens_serial_number_value_inv),
        ]),
        tag(6, "LensDiaphragmCount", &[
            Condition(|cx| {
                (cx.get("LensInfoSerial").truthy() || cx.get("RFLensType").truthy())
                    && !cx.get("LensInfoLayout2").truthy()
            }),
            Format("undef[3]"),
            RawConv(|v, _| unless(v == "\0\0\0" || v == b"\xff\xff\xff", v)),
            ValueConv(|v, _| unpack1("N", cat!["\0", v])),
            PrintConv(|v, _| if (v & 0x800000).truthy() { "Not supported".into() } else { v.clone() }),
        ]),
        tag(9, "LensAFCount", &[
            Condition(|cx| {
                (cx.get("LensInfoSerial").truthy() || cx.get("RFLensType").truthy())
                    && !cx.get("LensInfoLayout2").truthy()
            }),
            Format("undef[3]"),
            RawConv(|v, _| unless(v == "\0\0\0" || v == b"\xff\xff\xff", v)),
            ValueConv(|v, _| unpack1("N", cat!["\0", v])),
            PrintConv(|v, _| if (v & 0x800000).truthy() { "Not supported".into() } else { v.clone() }),
        ]),
        tag(12, "LensISCount", &[
            Condition(|cx| {
                (cx.get("LensInfoSerial").truthy() || cx.get("RFLensType").truthy())
                    && (cx.get("LensModel").is_undef() || re!(r"\bIS\b").is_match(cx.get("LensModel")))
            }),
            Format("undef[3]"),
            RawConv(|v, _| unless(v == "\0\0\0" || v == b"\xff\xff\xff", v)),
            ValueConv(|v, _| unpack1("N", cat!["\0", v])),
            PrintConv(|v, _| if (v & 0x800000).truthy() { "Not supported".into() } else { v.clone() }),
        ]),
        tag(15, "LensDriveCount3", &[
            Condition(|cx| {
                (cx.get("LensInfoSerial").truthy() || cx.get("RFLensType").truthy())
                    && cx.get("LensInfoLayout2").truthy()
            }),
            Format("undef[3]"),
            RawConv(|v, _| unless(v == "\0\0\0" || v == b"\xff\xff\xff", v)),
            ValueConv(|v, _| unpack1("N", cat!["\0", v])),
            PrintConv(|v, _| if (v & 0x800000).truthy() { "Not supported".into() } else { v.clone() }),
        ]),
    ],
    ..TableDef::binary_rw("Canon::LensInfo")
};

/// Level information.
pub static LEVEL_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(4, "RollAngle", &[
            ValueConv(|v, _| {
                let mut v = v.clone();
                if v > 1800 {
                    v -= 3600;
                }
                -v / 10
            }),
            ValueConvInv(|v, _| {
                let mut v = v.clone();
                if v > 0 {
                    v -= 360;
                }
                int(-v * 10 + 0.5)
            }),
        ]),
        tag(5, "PitchAngle", &[
            ValueConv(|v, _| {
                let mut v = v.clone();
                if v > 1800 {
                    v -= 3600;
                }
                v / 10
            }),
            ValueConvInv(|v, _| {
                let mut v = v.clone();
                if v < 0 {
                    v += 360;
                }
                int(v * 10 + 0.5)
            }),
        ]),
        tag(7, "FocalLength", &[
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| int(v * 10 + 0.5)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(8, "MinFocalLength2", &[
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| int(v * 10 + 0.5)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
        tag(9, "MaxFocalLength2", &[
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| int(v * 10 + 0.5)),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Canon::LevelInfo")
};

/// Auto Lighting Optimizer information (MakerNotes tag 0x4018)
pub static LIGHTING_OPT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "PeripheralIlluminationCorr", &[PrintMap(OFF_ON)]),
        tag(2, "AutoLightingOptimizer", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(3, "HighlightTonePriority", &[PrintMap(&[(0, "Off"), (1, "On"), (2, "Enhanced")])]),
        tag(4, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "On")])]),
        tag(5, "HighISONoiseReduction", &[PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")])]),
        tag(10, "DigitalLensOptimizer", &[PrintMap(&[(0, "Off"), (1, "Standard"), (2, "High")])]),
        tag(11, "DualPixelRaw", &[PrintMap(OFF_ON)]),
    ],
    ..TableDef::binary_rw("Canon::LightingOpt")
};

/// More color information (MakerNotes tag 0x4026)
pub static LOG_INFO: TableDef = TableDef {
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    priority: Some(0),
    tags: &[
        tag(4, "CompressionFormat", &[PrintMap(&[
            (0, "Editing (ALL-I)"),
            (1, "Standard (IPB)"),
            (2, "Light (IPB)"),
            (3, "Motion JPEG"),
            (4, "RAW"),
        ])]),
        tag(6, "Sharpness", &[RawConv(|v, _| unless(v == 0x7fffffff, v))]),
        tag(7, "Saturation", &[RawConv(|v, _| unless(v == 0x7fffffff, v)), PrintLookup(&SATURATION)]),
        tag(8, "ColorTone", &[RawConv(|v, _| unless(v == 0x7fffffff, v)), PrintLookup(&SATURATION)]),
        tag(9, "ColorSpace2", &[
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            PrintMap(&[(0, "BT.709"), (1, "BT.2020"), (2, "CinemaGamut")]),
        ]),
        tag(10, "ColorMatrix", &[
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            PrintMap(&[(0, "EOS Original"), (1, "Neutral")]),
        ]),
        tag(11, "CanonLogVersion", &[
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            PrintMap(&[(0, "OFF"), (1, "CLogV1"), (2, "CLogV2"), (3, "CLogV3")]),
        ]),
    ],
    ..TableDef::binary_rw("Canon::LogInfo")
};

/// Canon model ID numbers.
pub static CANON_MODEL_IDS: Names = &[
    (0x412, "EOS M50 / Kiss M"),
    (0x801, "PowerShot SX740 HS"),
    (0x804, "PowerShot G5 X Mark II"),
    (0x805, "PowerShot SX70 HS"),
    (0x808, "PowerShot G7 X Mark III"),
    (0x811, "EOS M6 Mark II"),
    (0x812, "EOS M200"),
    (0x1010000, "PowerShot A30"),
    (0x1040000, "PowerShot S300 / Digital IXUS 300 / IXY Digital 300"),
    (0x1060000, "PowerShot A20"),
    (0x1080000, "PowerShot A10"),
    (0x1090000, "PowerShot S110 / Digital IXUS v / IXY Digital 200"),
    (0x1100000, "PowerShot G2"),
    (0x1110000, "PowerShot S40"),
    (0x1120000, "PowerShot S30"),
    (0x1130000, "PowerShot A40"),
    (0x1140000, "EOS D30"),
    (0x1150000, "PowerShot A100"),
    (0x1160000, "PowerShot S200 / Digital IXUS v2 / IXY Digital 200a"),
    (0x1170000, "PowerShot A200"),
    (0x1180000, "PowerShot S330 / Digital IXUS 330 / IXY Digital 300a"),
    (0x1190000, "PowerShot G3"),
    (0x1210000, "PowerShot S45"),
    (0x1230000, "PowerShot SD100 / Digital IXUS II / IXY Digital 30"),
    (0x1240000, "PowerShot S230 / Digital IXUS v3 / IXY Digital 320"),
    (0x1250000, "PowerShot A70"),
    (0x1260000, "PowerShot A60"),
    (0x1270000, "PowerShot S400 / Digital IXUS 400 / IXY Digital 400"),
    (0x1290000, "PowerShot G5"),
    (0x1300000, "PowerShot A300"),
    (0x1310000, "PowerShot S50"),
    (0x1340000, "PowerShot A80"),
    (0x1350000, "PowerShot SD10 / Digital IXUS i / IXY Digital L"),
    (0x1360000, "PowerShot S1 IS"),
    (0x1370000, "PowerShot Pro1"),
    (0x1380000, "PowerShot S70"),
    (0x1390000, "PowerShot S60"),
    (0x1400000, "PowerShot G6"),
    (0x1410000, "PowerShot S500 / Digital IXUS 500 / IXY Digital 500"),
    (0x1420000, "PowerShot A75"),
    (0x1440000, "PowerShot SD110 / Digital IXUS IIs / IXY Digital 30a"),
    (0x1450000, "PowerShot A400"),
    (0x1470000, "PowerShot A310"),
    (0x1490000, "PowerShot A85"),
    (0x1520000, "PowerShot S410 / Digital IXUS 430 / IXY Digital 450"),
    (0x1530000, "PowerShot A95"),
    (0x1540000, "PowerShot SD300 / Digital IXUS 40 / IXY Digital 50"),
    (0x1550000, "PowerShot SD200 / Digital IXUS 30 / IXY Digital 40"),
    (0x1560000, "PowerShot A520"),
    (0x1570000, "PowerShot A510"),
    (0x1590000, "PowerShot SD20 / Digital IXUS i5 / IXY Digital L2"),
    (0x1640000, "PowerShot S2 IS"),
    (0x1650000, "PowerShot SD430 / Digital IXUS Wireless / IXY Digital Wireless"),
    (0x1660000, "PowerShot SD500 / Digital IXUS 700 / IXY Digital 600"),
    (0x1668000, "EOS D60"),
    (0x1700000, "PowerShot SD30 / Digital IXUS i Zoom / IXY Digital L3"),
    (0x1740000, "PowerShot A430"),
    (0x1750000, "PowerShot A410"),
    (0x1760000, "PowerShot S80"),
    (0x1780000, "PowerShot A620"),
    (0x1790000, "PowerShot A610"),
    (0x1800000, "PowerShot SD630 / Digital IXUS 65 / IXY Digital 80"),
    (0x1810000, "PowerShot SD450 / Digital IXUS 55 / IXY Digital 60"),
    (0x1820000, "PowerShot TX1"),
    (0x1870000, "PowerShot SD400 / Digital IXUS 50 / IXY Digital 55"),
    (0x1880000, "PowerShot A420"),
    (0x1890000, "PowerShot SD900 / Digital IXUS 900 Ti / IXY Digital 1000"),
    (0x1900000, "PowerShot SD550 / Digital IXUS 750 / IXY Digital 700"),
    (0x1920000, "PowerShot A700"),
    (0x1940000, "PowerShot SD700 IS / Digital IXUS 800 IS / IXY Digital 800 IS"),
    (0x1950000, "PowerShot S3 IS"),
    (0x1960000, "PowerShot A540"),
    (0x1970000, "PowerShot SD600 / Digital IXUS 60 / IXY Digital 70"),
    (0x1980000, "PowerShot G7"),
    (0x1990000, "PowerShot A530"),
    (0x2000000, "PowerShot SD800 IS / Digital IXUS 850 IS / IXY Digital 900 IS"),
    (0x2010000, "PowerShot SD40 / Digital IXUS i7 / IXY Digital L4"),
    (0x2020000, "PowerShot A710 IS"),
    (0x2030000, "PowerShot A640"),
    (0x2040000, "PowerShot A630"),
    (0x2090000, "PowerShot S5 IS"),
    (0x2100000, "PowerShot A460"),
    (0x2120000, "PowerShot SD850 IS / Digital IXUS 950 IS / IXY Digital 810 IS"),
    (0x2130000, "PowerShot A570 IS"),
    (0x2140000, "PowerShot A560"),
    (0x2150000, "PowerShot SD750 / Digital IXUS 75 / IXY Digital 90"),
    (0x2160000, "PowerShot SD1000 / Digital IXUS 70 / IXY Digital 10"),
    (0x2180000, "PowerShot A550"),
    (0x2190000, "PowerShot A450"),
    (0x2230000, "PowerShot G9"),
    (0x2240000, "PowerShot A650 IS"),
    (0x2260000, "PowerShot A720 IS"),
    (0x2290000, "PowerShot SX100 IS"),
    (0x2300000, "PowerShot SD950 IS / Digital IXUS 960 IS / IXY Digital 2000 IS"),
    (0x2310000, "PowerShot SD870 IS / Digital IXUS 860 IS / IXY Digital 910 IS"),
    (0x2320000, "PowerShot SD890 IS / Digital IXUS 970 IS / IXY Digital 820 IS"),
    (0x2360000, "PowerShot SD790 IS / Digital IXUS 90 IS / IXY Digital 95 IS"),
    (0x2370000, "PowerShot SD770 IS / Digital IXUS 85 IS / IXY Digital 25 IS"),
    (0x2380000, "PowerShot A590 IS"),
    (0x2390000, "PowerShot A580"),
    (0x2420000, "PowerShot A470"),
    (0x2430000, "PowerShot SD1100 IS / Digital IXUS 80 IS / IXY Digital 20 IS"),
    (0x2460000, "PowerShot SX1 IS"),
    (0x2470000, "PowerShot SX10 IS"),
    (0x2480000, "PowerShot A1000 IS"),
    (0x2490000, "PowerShot G10"),
    (0x2510000, "PowerShot A2000 IS"),
    (0x2520000, "PowerShot SX110 IS"),
    (0x2530000, "PowerShot SD990 IS / Digital IXUS 980 IS / IXY Digital 3000 IS"),
    (0x2540000, "PowerShot SD880 IS / Digital IXUS 870 IS / IXY Digital 920 IS"),
    (0x2550000, "PowerShot E1"),
    (0x2560000, "PowerShot D10"),
    (0x2570000, "PowerShot SD960 IS / Digital IXUS 110 IS / IXY Digital 510 IS"),
    (0x2580000, "PowerShot A2100 IS"),
    (0x2590000, "PowerShot A480"),
    (0x2600000, "PowerShot SX200 IS"),
    (0x2610000, "PowerShot SD970 IS / Digital IXUS 990 IS / IXY Digital 830 IS"),
    (0x2620000, "PowerShot SD780 IS / Digital IXUS 100 IS / IXY Digital 210 IS"),
    (0x2630000, "PowerShot A1100 IS"),
    (0x2640000, "PowerShot SD1200 IS / Digital IXUS 95 IS / IXY Digital 110 IS"),
    (0x2700000, "PowerShot G11"),
    (0x2710000, "PowerShot SX120 IS"),
    (0x2720000, "PowerShot S90"),
    (0x2750000, "PowerShot SX20 IS"),
    (0x2760000, "PowerShot SD980 IS / Digital IXUS 200 IS / IXY Digital 930 IS"),
    (0x2770000, "PowerShot SD940 IS / Digital IXUS 120 IS / IXY Digital 220 IS"),
    (0x2800000, "PowerShot A495"),
    (0x2810000, "PowerShot A490"),
    (0x2820000, "PowerShot A3100/A3150 IS"),
    (0x2830000, "PowerShot A3000 IS"),
    (0x2840000, "PowerShot SD1400 IS / IXUS 130 / IXY 400F"),
    (0x2850000, "PowerShot SD1300 IS / IXUS 105 / IXY 200F"),
    (0x2860000, "PowerShot SD3500 IS / IXUS 210 / IXY 10S"),
    (0x2870000, "PowerShot SX210 IS"),
    (0x2880000, "PowerShot SD4000 IS / IXUS 300 HS / IXY 30S"),
    (0x2890000, "PowerShot SD4500 IS / IXUS 1000 HS / IXY 50S"),
    (0x2920000, "PowerShot G12"),
    (0x2930000, "PowerShot SX30 IS"),
    (0x2940000, "PowerShot SX130 IS"),
    (0x2950000, "PowerShot S95"),
    (0x2980000, "PowerShot A3300 IS"),
    (0x2990000, "PowerShot A3200 IS"),
    (0x3000000, "PowerShot ELPH 500 HS / IXUS 310 HS / IXY 31S"),
    (0x3010000, "PowerShot Pro90 IS"),
    (0x3010001, "PowerShot A800"),
    (0x3020000, "PowerShot ELPH 100 HS / IXUS 115 HS / IXY 210F"),
    (0x3030000, "PowerShot SX230 HS"),
    (0x3040000, "PowerShot ELPH 300 HS / IXUS 220 HS / IXY 410F"),
    (0x3050000, "PowerShot A2200"),
    (0x3060000, "PowerShot A1200"),
    (0x3070000, "PowerShot SX220 HS"),
    (0x3080000, "PowerShot G1 X"),
    (0x3090000, "PowerShot SX150 IS"),
    (0x3100000, "PowerShot ELPH 510 HS / IXUS 1100 HS / IXY 51S"),
    (0x3110000, "PowerShot S100 (new)"),
    (0x3120000, "PowerShot ELPH 310 HS / IXUS 230 HS / IXY 600F"),
    (0x3130000, "PowerShot SX40 HS"),
    (0x3140000, "IXY 32S"),
    (0x3160000, "PowerShot A1300"),
    (0x3170000, "PowerShot A810"),
    (0x3180000, "PowerShot ELPH 320 HS / IXUS 240 HS / IXY 420F"),
    (0x3190000, "PowerShot ELPH 110 HS / IXUS 125 HS / IXY 220F"),
    (0x3200000, "PowerShot D20"),
    (0x3210000, "PowerShot A4000 IS"),
    (0x3220000, "PowerShot SX260 HS"),
    (0x3230000, "PowerShot SX240 HS"),
    (0x3240000, "PowerShot ELPH 530 HS / IXUS 510 HS / IXY 1"),
    (0x3250000, "PowerShot ELPH 520 HS / IXUS 500 HS / IXY 3"),
    (0x3260000, "PowerShot A3400 IS"),
    (0x3270000, "PowerShot A2400 IS"),
    (0x3280000, "PowerShot A2300"),
    (0x3320000, "PowerShot S100V"),
    (0x3330000, "PowerShot G15"),
    (0x3340000, "PowerShot SX50 HS"),
    (0x3350000, "PowerShot SX160 IS"),
    (0x3360000, "PowerShot S110 (new)"),
    (0x3370000, "PowerShot SX500 IS"),
    (0x3380000, "PowerShot N"),
    (0x3390000, "IXUS 245 HS / IXY 430F"),
    (0x3400000, "PowerShot SX280 HS"),
    (0x3410000, "PowerShot SX270 HS"),
    (0x3420000, "PowerShot A3500 IS"),
    (0x3430000, "PowerShot A2600"),
    (0x3440000, "PowerShot SX275 HS"),
    (0x3450000, "PowerShot A1400"),
    (0x3460000, "PowerShot ELPH 130 IS / IXUS 140 / IXY 110F"),
    (0x3470000, "PowerShot ELPH 115/120 IS / IXUS 132/135 / IXY 90F/100F"),
    (0x3490000, "PowerShot ELPH 330 HS / IXUS 255 HS / IXY 610F"),
    (0x3510000, "PowerShot A2500"),
    (0x3540000, "PowerShot G16"),
    (0x3550000, "PowerShot S120"),
    (0x3560000, "PowerShot SX170 IS"),
    (0x3580000, "PowerShot SX510 HS"),
    (0x3590000, "PowerShot S200 (new)"),
    (0x3600000, "IXY 620F"),
    (0x3610000, "PowerShot N100"),
    (0x3640000, "PowerShot G1 X Mark II"),
    (0x3650000, "PowerShot D30"),
    (0x3660000, "PowerShot SX700 HS"),
    (0x3670000, "PowerShot SX600 HS"),
    (0x3680000, "PowerShot ELPH 140 IS / IXUS 150 / IXY 130"),
    (0x3690000, "PowerShot ELPH 135 / IXUS 145 / IXY 120"),
    (0x3700000, "PowerShot ELPH 340 HS / IXUS 265 HS / IXY 630"),
    (0x3710000, "PowerShot ELPH 150 IS / IXUS 155 / IXY 140"),
    (0x3740000, "EOS M3"),
    (0x3750000, "PowerShot SX60 HS"),
    (0x3760000, "PowerShot SX520 HS"),
    (0x3770000, "PowerShot SX400 IS"),
    (0x3780000, "PowerShot G7 X"),
    (0x3790000, "PowerShot N2"),
    (0x3800000, "PowerShot SX530 HS"),
    (0x3820000, "PowerShot SX710 HS"),
    (0x3830000, "PowerShot SX610 HS"),
    (0x3840000, "EOS M10"),
    (0x3850000, "PowerShot G3 X"),
    (0x3860000, "PowerShot ELPH 165 HS / IXUS 165 / IXY 160"),
    (0x3870000, "PowerShot ELPH 160 / IXUS 160"),
    (0x3880000, "PowerShot ELPH 350 HS / IXUS 275 HS / IXY 640"),
    (0x3890000, "PowerShot ELPH 170 IS / IXUS 170"),
    (0x3910000, "PowerShot SX410 IS"),
    (0x3930000, "PowerShot G9 X"),
    (0x3940000, "EOS M5"),
    (0x3950000, "PowerShot G5 X"),
    (0x3970000, "PowerShot G7 X Mark II"),
    (0x3980000, "EOS M100"),
    (0x3990000, "PowerShot ELPH 360 HS / IXUS 285 HS / IXY 650"),
    (0x4010000, "PowerShot SX540 HS"),
    (0x4020000, "PowerShot SX420 IS"),
    (0x4030000, "PowerShot ELPH 190 IS / IXUS 180 / IXY 190"),
    (0x4040000, "PowerShot G1"),
    (0x4040001, "PowerShot ELPH 180 IS / IXUS 175 / IXY 180"),
    (0x4050000, "PowerShot SX720 HS"),
    (0x4060000, "PowerShot SX620 HS"),
    (0x4070000, "EOS M6"),
    (0x4100000, "PowerShot G9 X Mark II"),
    (0x4150000, "PowerShot ELPH 185 / IXUS 185 / IXY 200"),
    (0x4160000, "PowerShot SX430 IS"),
    (0x4170000, "PowerShot SX730 HS"),
    (0x4180000, "PowerShot G1 X Mark III"),
    (0x6040000, "PowerShot S100 / Digital IXUS / IXY Digital"),
    (0x40000227, "EOS C50"),
    (0x4007d673, "DC19/DC21/DC22"),
    (0x4007d674, "XH A1"),
    (0x4007d675, "HV10"),
    (0x4007d676, "MD130/MD140/MD150/MD160/ZR850"),
    (0x4007d777, "DC50"),
    (0x4007d778, "HV20"),
    (0x4007d779, "DC211"),
    (0x4007d77a, "HG10"),
    (0x4007d77b, "HR10"),
    (0x4007d77d, "MD255/ZR950"),
    (0x4007d81c, "HF11"),
    (0x4007d878, "HV30"),
    (0x4007d87c, "XH A1S"),
    (0x4007d87e, "DC301/DC310/DC311/DC320/DC330"),
    (0x4007d87f, "FS100"),
    (0x4007d880, "HF10"),
    (0x4007d882, "HG20/HG21"),
    (0x4007d925, "HF21"),
    (0x4007d926, "HF S11"),
    (0x4007d978, "HV40"),
    (0x4007d987, "DC410/DC411/DC420"),
    (0x4007d988, "FS19/FS20/FS21/FS22/FS200"),
    (0x4007d989, "HF20/HF200"),
    (0x4007d98a, "HF S10/S100"),
    (0x4007da8e, "HF R10/R16/R17/R18/R100/R106"),
    (0x4007da8f, "HF M30/M31/M36/M300/M306"),
    (0x4007da90, "HF S20/S21/S200"),
    (0x4007da92, "FS31/FS36/FS37/FS300/FS305/FS306/FS307"),
    (0x4007dca0, "EOS C300"),
    (0x4007dda9, "HF G25"),
    (0x4007dfb4, "XC10"),
    (0x4007e1c3, "EOS C200"),
    (0x80000001, "EOS-1D"),
    (0x80000167, "EOS-1DS"),
    (0x80000168, "EOS 10D"),
    (0x80000169, "EOS-1D Mark III"),
    (0x80000170, "EOS Digital Rebel / 300D / Kiss Digital"),
    (0x80000174, "EOS-1D Mark II"),
    (0x80000175, "EOS 20D"),
    (0x80000176, "EOS Digital Rebel XSi / 450D / Kiss X2"),
    (0x80000188, "EOS-1Ds Mark II"),
    (0x80000189, "EOS Digital Rebel XT / 350D / Kiss Digital N"),
    (0x80000190, "EOS 40D"),
    (0x80000213, "EOS 5D"),
    (0x80000215, "EOS-1Ds Mark III"),
    (0x80000218, "EOS 5D Mark II"),
    (0x80000219, "WFT-E1"),
    (0x80000232, "EOS-1D Mark II N"),
    (0x80000234, "EOS 30D"),
    (0x80000236, "EOS Digital Rebel XTi / 400D / Kiss Digital X"),
    (0x80000241, "WFT-E2"),
    (0x80000246, "WFT-E3"),
    (0x80000250, "EOS 7D"),
    (0x80000252, "EOS Rebel T1i / 500D / Kiss X3"),
    (0x80000254, "EOS Rebel XS / 1000D / Kiss F"),
    (0x80000261, "EOS 50D"),
    (0x80000269, "EOS-1D X"),
    (0x80000270, "EOS Rebel T2i / 550D / Kiss X4"),
    (0x80000271, "WFT-E4"),
    (0x80000273, "WFT-E5"),
    (0x80000281, "EOS-1D Mark IV"),
    (0x80000285, "EOS 5D Mark III"),
    (0x80000286, "EOS Rebel T3i / 600D / Kiss X5"),
    (0x80000287, "EOS 60D"),
    (0x80000288, "EOS Rebel T3 / 1100D / Kiss X50"),
    (0x80000289, "EOS 7D Mark II"),
    (0x80000297, "WFT-E2 II"),
    (0x80000298, "WFT-E4 II"),
    (0x80000301, "EOS Rebel T4i / 650D / Kiss X6i"),
    (0x80000302, "EOS 6D"),
    (0x80000324, "EOS-1D C"),
    (0x80000325, "EOS 70D"),
    (0x80000326, "EOS Rebel T5i / 700D / Kiss X7i"),
    (0x80000327, "EOS Rebel T5 / 1200D / Kiss X70 / Hi"),
    (0x80000328, "EOS-1D X Mark II"),
    (0x80000331, "EOS M"),
    (0x80000346, "EOS Rebel SL1 / 100D / Kiss X7"),
    (0x80000347, "EOS Rebel T6s / 760D / 8000D"),
    (0x80000349, "EOS 5D Mark IV"),
    (0x80000350, "EOS 80D"),
    (0x80000355, "EOS M2"),
    (0x80000382, "EOS 5DS"),
    (0x80000393, "EOS Rebel T6i / 750D / Kiss X8i"),
    (0x80000401, "EOS 5DS R"),
    (0x80000404, "EOS Rebel T6 / 1300D / Kiss X80"),
    (0x80000405, "EOS Rebel T7i / 800D / Kiss X9i"),
    (0x80000406, "EOS 6D Mark II"),
    (0x80000408, "EOS 77D / 9000D"),
    (0x80000417, "EOS Rebel SL2 / 200D / Kiss X9"),
    (0x80000421, "EOS R5"),
    (0x80000422, "EOS Rebel T100 / 4000D / 3000D"),
    (0x80000424, "EOS R"),
    (0x80000428, "EOS-1D X Mark III"),
    (0x80000432, "EOS Rebel T7 / 2000D / 1500D / Kiss X90"),
    (0x80000433, "EOS RP"),
    (0x80000435, "EOS Rebel T8i / 850D / X10i"),
    (0x80000436, "EOS SL3 / 250D / Kiss X10"),
    (0x80000437, "EOS 90D"),
    (0x80000450, "EOS R3"),
    (0x80000453, "EOS R6"),
    (0x80000464, "EOS R7"),
    (0x80000465, "EOS R10"),
    (0x80000467, "PowerShot ZOOM"),
    (0x80000468, "EOS M50 Mark II / Kiss M2"),
    (0x80000480, "EOS R50"),
    (0x80000481, "EOS R6 Mark II"),
    (0x80000487, "EOS R8"),
    (0x80000491, "PowerShot V10"),
    (0x80000495, "EOS R1"),
    (0x80000496, "EOS R5 Mark II"),
    (0x80000497, "PowerShot V1"),
    (0x80000498, "EOS R100"),
    (0x80000516, "EOS R50 V"),
    (0x80000518, "EOS R6 Mark III"),
    (0x80000520, "EOS D2000C"),
    (0x80000543, "EOS R8 Mark II"),
    (0x80000560, "EOS D6000C"),
];

/// Canon EXIF Maker Notes.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_canon),
    check: Some(check_exif),
    data_members: &[id(0x0007)],
    tags: &[
        tag(0x0001, "CanonCameraSettings", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&CAMERA_SETTINGS)
        })]),
        tag(0x0002, "CanonFocalLength", &[SubTable(&FOCAL_LENGTH)]),
        tag(0x0003, "CanonFlashInfo", &[Unknown]),
        tag(0x0004, "CanonShotInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&SHOT_INFO)
        })]),
        tag(0x0005, "CanonPanorama", &[SubTable(&PANORAMA)]),
        tag(0x0006, "CanonImageType", &[Group2("Image"), Writable("string")]),
        tag(0x0007, "CanonFirmwareVersion", &[
            Writable("string"),
            RawConv(|v, cx| {
                if let Some(c) = re!(r"(\d+\.\d+\.\d+)").captures(v) {
                    cx.set("CanonFirmVer", &c[1]);
                }
                v.clone()
            }),
        ]),
        tag(0x0008, "FileNumber", &[
            Group2("Image"),
            Writable("int32u"),
            PrintConv(|v, _| re!(r"(\d+)(\d{4})").replace(v, "$1-$2")),
            PrintConvInv(|v, _| re!("-").replace_all(v, "")),
        ]),
        tag(0x0009, "OwnerName", &[
            Writable("string"),
            ValueConvInv(|v, _| {
                let mut v = v.clone();
                if v.len() < 31 {
                    v = cat![v, repeat("\0", (Value::from(31) - Value::from(v.len())).to_int())];
                }
                v
            }),
        ]),
        tag(0x000a, "UnknownD30", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&UNKNOWN_D30)
        })]),
        choice(id(0x000c), &[
            info("SerialNumber", &[
                Condition(|cx| re!(r"EOS D30\b").is_match(cx.model())),
                Writable("int32u"),
                PrintConv(|v, _| sprintf!("%.4x%.5d", v >> 16, v & 0xffff)),
                PrintConvInv(|v, _| {
                    if let Some(c) = re!(r"(.*)-?(\d{5})$").captures(v) { (hex(&c[1]) << 16) + &c[2] } else { Undef }
                }),
            ]),
            info("SerialNumber", &[
                Condition(|cx| cx.model().contains("EOS-1D")),
                Writable("int32u"),
                PrintConv(|v, _| sprintf!("%.6u", v)),
                PrintConvInv(|v, _| v.clone()),
            ]),
            info("SerialNumber", &[
                Writable("int32u"),
                PrintConv(|v, _| sprintf!("%.10u", v)),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(0x000d), &[
            info("CanonCameraInfo1D", &[
                DataCondition(|cx| {
                    cx.keep("CameraInfoCount", cx.count.clone()).truthy() && re!(r"\b1DS?$").is_match(cx.model())
                }),
                SubTable(&CAMERA_INFO_1D),
            ]),
            info("CanonCameraInfo1DmkII", &[
                Condition(|cx| re!(r"\b1Ds? Mark II$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_1D_MK_II),
            ]),
            info("CanonCameraInfo1DmkIIN", &[
                Condition(|cx| re!(r"\b1Ds? Mark II N$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_1D_MK_IIN),
            ]),
            info("CanonCameraInfo1DmkIII", &[
                Condition(|cx| re!(r"\b1Ds? Mark III$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_1D_MK_III),
            ]),
            info("CanonCameraInfo1DmkIV", &[
                Condition(|cx| re!(r"\b1D Mark IV$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_1D_MK_IV),
            ]),
            info("CanonCameraInfo1DX", &[
                Condition(|cx| re!("EOS-1D X$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_1DX),
            ]),
            info("CanonCameraInfo5D", &[
                Condition(|cx| re!("EOS 5D$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_5D),
            ]),
            info("CanonCameraInfo5DmkII", &[
                Condition(|cx| re!("EOS 5D Mark II$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_5D_MK_II),
            ]),
            info("CanonCameraInfo5DmkIII", &[
                Condition(|cx| re!("EOS 5D Mark III$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_5D_MK_III),
            ]),
            info("CanonCameraInfo6D", &[
                Condition(|cx| re!("EOS 6D$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_6D),
            ]),
            info("CanonCameraInfo7D", &[
                Condition(|cx| re!("EOS 7D$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_7D),
            ]),
            info("CanonCameraInfo40D", &[
                Condition(|cx| re!("EOS 40D$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_40D),
            ]),
            info("CanonCameraInfo50D", &[
                Condition(|cx| re!("EOS 50D$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_50D),
            ]),
            info("CanonCameraInfo60D", &[
                Condition(|cx| re!("EOS 60D$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_60D),
            ]),
            info("CanonCameraInfo70D", &[
                Condition(|cx| re!("EOS 70D$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_70D),
            ]),
            info("CanonCameraInfo80D", &[
                Condition(|cx| re!("EOS 80D$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_80D),
            ]),
            info("CanonCameraInfo450D", &[
                Condition(|cx| re!(r"\b(450D|REBEL XSi|Kiss X2)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_450D),
            ]),
            info("CanonCameraInfo500D", &[
                Condition(|cx| re!(r"\b(500D|REBEL T1i|Kiss X3)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_500D),
            ]),
            info("CanonCameraInfo550D", &[
                Condition(|cx| re!(r"\b(550D|REBEL T2i|Kiss X4)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_550D),
            ]),
            info("CanonCameraInfo600D", &[
                Condition(|cx| re!(r"\b(600D|REBEL T3i|Kiss X5)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_600D),
            ]),
            info("CanonCameraInfo650D", &[
                Condition(|cx| re!(r"\b(650D|REBEL T4i|Kiss X6i)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_650D),
            ]),
            info("CanonCameraInfo700D", &[
                Condition(|cx| re!(r"\b(700D|REBEL T5i|Kiss X7i)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_650D),
            ]),
            info("CanonCameraInfo750D", &[
                Condition(|cx| re!(r"\b(750D|Rebel T6i|Kiss X8i)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_750D),
            ]),
            info("CanonCameraInfo760D", &[
                Condition(|cx| re!(r"\b(760D|Rebel T6s|8000D)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_750D),
            ]),
            info("CanonCameraInfo1000D", &[
                Condition(|cx| re!(r"\b(1000D|REBEL XS|Kiss F)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_1000D),
            ]),
            info("CanonCameraInfo1100D", &[
                Condition(|cx| re!(r"\b(1100D|REBEL T3|Kiss X50)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_600D),
            ]),
            info("CanonCameraInfo1200D", &[
                Condition(|cx| re!(r"\b(1200D|REBEL T5|Kiss X70)\b").is_match(cx.model())),
                SubTable(&CAMERA_INFO_60D),
            ]),
            info("CanonCameraInfoR3", &[
                DataCondition(|cx| {
                    re!(r"\bEOS R3$").is_match(cx.model()) && cx.count == 4608 && cx.data.starts_with(b"\xbb\xcc")
                }),
                SubTable(&CAMERA_INFO_R3),
            ]),
            info("CanonCameraInfoR5m2", &[
                Condition(|cx| re!(r"\bEOS (R1|R5m2)$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_R5M2),
            ]),
            info("CanonCameraInfoR6", &[
                Condition(|cx| re!(r"\bEOS R[56]$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_R6),
            ]),
            info("CanonCameraInfoR6m2", &[
                Condition(|cx| re!(r"\bEOS (R6m2|R8|R50)$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_R6M2),
            ]),
            info("CanonCameraInfoR6m3", &[
                Condition(|cx| re!(r"\bEOS R(6 Mark III|6 V|8 Mark II)$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_R6M3),
            ]),
            info("CanonCameraInfoR7", &[
                DataCondition(|cx| {
                    re!(r"\bEOS R(7|10)$").is_match(cx.model())
                        && cx.count == 4608
                        && cx.data.starts_with(b"\xbb\xcc")
                }),
                SubTable(&CAMERA_INFO_R7),
            ]),
            info("CanonCameraInfoR50V", &[
                Condition(|cx| re!(r"\bEOS R50 V$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_R50V),
            ]),
            info("CanonCameraInfoR100", &[
                DataCondition(|cx| {
                    re!(r"\bEOS R100$").is_match(cx.model()) && cx.count == 4608 && cx.data.starts_with(b"\xbb\xbb")
                }),
                SubTable(&CAMERA_INFO_R100),
            ]),
            info("CanonCameraInfoRP", &[
                Condition(|cx| re!(r"\bEOS RP$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_RP),
            ]),
            info("CanonCameraInfoG5XII", &[
                Condition(|cx| re!(r"\bG5 X Mark II$").is_match(cx.model())),
                SubTable(&CAMERA_INFO_G5XII),
            ]),
            info("CanonCameraInfoPowerShot", &[
                DataCondition(|cx| cx.format == "int32u" && (cx.count == 138 || cx.count == 148)),
                SubTable(&CAMERA_INFO_POWERSHOT),
            ]),
            info("CanonCameraInfoPowerShot2", &[
                DataCondition(|cx| {
                    cx.format == "int32u"
                        && (cx.count == 156
                            || cx.count == 162
                            || cx.count == 167
                            || cx.count == 171
                            || cx.count == 264)
                }),
                SubTable(&CAMERA_INFO_POWERSHOT2),
            ]),
            info("CanonCameraInfoUnknown32", &[
                DataCondition(|cx| cx.format.starts_with("int32")),
                SubTable(&CAMERA_INFO_UNKNOWN32),
            ]),
            info("CanonCameraInfoUnknown16", &[
                DataCondition(|cx| cx.format.starts_with("int16")),
                SubTable(&CAMERA_INFO_UNKNOWN16),
            ]),
            info("CanonCameraInfoUnknown", &[SubTable(&CAMERA_INFO_UNKNOWN)]),
        ]),
        tag(0x000e, "CanonFileLength", &[Group2("Image"), Writable("int32u")]),
        choice(id(0x000f), &[
            info("CustomFunctions1D", &[
                Condition(|cx| cx.model().contains("EOS-1D")),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_1D)
                }),
            ]),
            info("CustomFunctions5D", &[
                Condition(|cx| cx.model().contains("EOS 5D")),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_5D)
                }),
            ]),
            info("CustomFunctions10D", &[
                Condition(|cx| cx.model().contains("EOS 10D")),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_10D)
                }),
            ]),
            info("CustomFunctions20D", &[
                Condition(|cx| cx.model().contains("EOS 20D")),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_20D)
                }),
            ]),
            info("CustomFunctions30D", &[
                Condition(|cx| cx.model().contains("EOS 30D")),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_30D)
                }),
            ]),
            info("CustomFunctions350D", &[
                Condition(|cx| re!(r"\b(350D|REBEL XT|Kiss Digital N)\b").is_match(cx.model())),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_350D)
                }),
            ]),
            info("CustomFunctions400D", &[
                Condition(|cx| re!(r"\b(400D|REBEL XTi|Kiss Digital X|K236)\b").is_match(cx.model())),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_400D)
                }),
            ]),
            info("CustomFunctionsD30", &[
                Condition(|cx| re!(r"EOS D30\b").is_match(cx.model())),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_D30)
                }),
            ]),
            info("CustomFunctionsD60", &[
                Condition(|cx| re!(r"EOS D60\b").is_match(cx.model())),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size - 2, f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_D30)
                }),
            ]),
            info("CustomFunctionsUnknown", &[SubDirectory(&SubDir {
                validate: Some(|f| validate(f.data, f.start, &[f.size])),
                ..SubDir::of(&canon_custom::FUNCS_UNKNOWN)
            })]),
        ]),
        tag(0x0010, "CanonModelID", &[Writable("int32u"), PrintHex, PrintMap(CANON_MODEL_IDS)]),
        tag(0x0011, "MovieInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&MOVIE_INFO)
        })]),
        tag(0x0012, "CanonAFInfo", &[
            DataCondition(|cx| {
                cx.set("AFInfoCount", cx.count.clone());
                cx.get("AFInfoCount").truthy()
            }),
            SubDirectory(&SubDir {
                validate: Some(|f| validate_af_info(&f.data.to_str(), f.start, f.size)),
                ..SubDir::of(&AF_INFO)
            }),
        ]),
        tag(0x0013, "ThumbnailImageValidArea", &[Count(4), Writable("int16u")]),
        tag(0x0015, "SerialNumberFormat", &[
            Writable("int32u"),
            PrintHex,
            PrintMap(&[(0x90000000, "Format 1"), (0xa0000000, "Format 2")]),
        ]),
        tag(0x001a, "SuperMacro", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On (1)"), (2, "On (2)")])]),
        tag(0x001c, "DateStampMode", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "Date"), (2, "Date & Time")])]),
        tag(0x001d, "MyColors", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&MY_COLORS)
        })]),
        tag(0x001e, "FirmwareRevision", &[
            Writable("int32u"),
            PrintConv(firmware_revision),
            PrintConvInv(|v, _| {
                let t = re!("(?i)Alpha ?").replace(v, "a");
                let t = re!("(?i)Beta ?").replace(&t, "b");
                let t = re!(r"(?i)Unknown ?\((.)\)").replace(&t, "$1");
                let t = re!(r" ?rev ?(.)\.").replace(&t, "0$1");
                let t = re!(" ?rev ?").replace(&t, "");
                let t = t.tr("a-fA-F0-9", "", "dc");
                hex(&t)
            }),
        ]),
        tag(0x0023, "Categories", &[
            StartsWith(b"\x08\0\0\0"),
            Format("int32u"),
            Count(2),
            Writable("int32u"),
            ValueConv(|v, _| re!("^8 ").replace(v, "")),
            ValueConvInv(|v, _| cat!["8 ", v]),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[
                    (0, "People"),
                    (1, "Scenery"),
                    (2, "Events"),
                    (3, "User 1"),
                    (4, "User 2"),
                    (5, "User 3"),
                    (6, "To Do"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0024, "FaceDetect1", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&FACE_DETECT1)
        })]),
        tag(0x0025, "FaceDetect2", &[SubTable(&FACE_DETECT2)]),
        tag(0x0026, "CanonAFInfo2", &[
            DataCondition(|cx| !cx.data.starts_with("\0\0\0\0")),
            SubDirectory(&SubDir {
                validate: Some(|f| validate(f.data, f.start, &[f.size])),
                ..SubDir::of(&AF_INFO2)
            }),
        ]),
        tag(0x0027, "ContrastInfo", &[StartsWith(b"\n\0"), SubTable(&CONTRAST_INFO)]),
        tag(0x0028, "ImageUniqueID", &[
            Group2("Image"),
            Format("undef"),
            Writable("int8u"),
            RawConv(|v, _| unless(text_eq(v, repeat("\0", 16)), v)),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(|v, _| pack!("H*", v)),
        ]),
        tag(0x0029, "WBInfo", &[SubTable(&WB_INFO)]),
        tag(0x002f, "FaceDetect3", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&FACE_DETECT3)
        })]),
        tag(0x0031, "SmartAutoScene", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&SMART_AUTO_SCENE)
        })]),
        tag(0x0035, "TimeInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&TIME_INFO)
        })]),
        tag(0x0038, "BatteryType", &[
            DataCondition(|cx| cx.count == 76),
            Writable("undef"),
            RawConv(|v, _| re!(r"(?s)^.{4}([^\x00]+)").find(v, 1)),
            RawConvInv(|v, _| cat!["L\0\0\0", v, repeat("\0", 72)].substr(0, 76)),
        ]),
        tag(0x003c, "AFInfo3", &[
            Condition(|cx| {
                cx.set("AFInfo3", 1);
                true
            }),
            SubDirectory(&SubDir {
                validate: Some(|f| validate(f.data, f.start, &[f.size])),
                ..SubDir::of(&AF_INFO2)
            }),
        ]),
        tag(0x0081, "RawDataOffset", &[]),
        tag(0x0082, "RawDataLength", &[]),
        tag(0x0083, "OriginalDecisionDataOffset", &[
            Protected(2),
            Writable("int32u"),
            DataTag("OriginalDecisionData"),
            IsOffsetIf(|v, cx| if v.truthy() { Value::bool(cx.get("FILE_TYPE") != "JPEG") } else { v.clone() }),
            OffsetPair(1),
        ]),
        tag(0x0090, "CustomFunctions1D", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&canon_custom::FUNCTIONS_1D)
        })]),
        tag(0x0091, "PersonalFunctions", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&canon_custom::PERSONAL_FUNCS)
        })]),
        tag(0x0092, "PersonalFunctionValues", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&canon_custom::PERSONAL_FUNC_VALUES)
        })]),
        tag(0x0093, "CanonFileInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&FILE_INFO)
        })]),
        tag(0x0094, "AFPointsInFocus1D", &[PrintConv(|v, _| print_af_points_1d(v).into())]),
        tag(0x0095, "LensModel", &[Writable("string"), RawConv(|v, cx| cx.keep("LensModel", v))]),
        choice(id(0x0096), &[
            info("SerialInfo", &[Condition(|cx| cx.model().contains("EOS 5D")), SubTable(&SERIAL_INFO)]),
            info("InternalSerialNumber", &[
                Writable("string"),
                ValueConv(|v, _| re!(r"\xff+$").replace(v, "")),
                ValueConvInv(|v, _| v.clone()),
            ]),
        ]),
        tag(0x0097, "DustRemovalData", &[Binary, Protected(1), Writable("undef")]),
        tag(0x0098, "CropInfo", &[SubTable(&CROP_INFO)]),
        tag(0x0099, "CustomFunctions2", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&canon_custom::FUNCTIONS2)
        })]),
        tag(0x009a, "AspectInfo", &[SubTable(&ASPECT_INFO)]),
        tag(0x00a0, "ProcessingInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&PROCESSING)
        })]),
        tag(0x00a1, "ToneCurveTable", &[
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x00a2, "SharpnessTable", &[
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x00a3, "SharpnessFreqTable", &[
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x00a4, "WhiteBalanceTable", &[
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x00a9, "ColorBalance", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&COLOR_BALANCE)
        })]),
        tag(0x00aa, "MeasuredColor", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&MEASURED_COLOR)
        })]),
        tag(0x00ae, "ColorTemperature", &[Writable("int16u")]),
        tag(0x00b0, "CanonFlags", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&FLAGS)
        })]),
        tag(0x00b1, "ModifiedInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&MODIFIED_INFO)
        })]),
        tag(0x00b2, "ToneCurveMatching", &[
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x00b3, "WhiteBalanceMatching", &[
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x00b4, "ColorSpace", &[Writable("int16u"), PrintMap(&[(1, "sRGB"), (2, "Adobe RGB"), (65535, "n/a")])]),
        tag(0x00b6, "PreviewImageInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| f.size % 2 == 0 && validate(f.data, f.start, &[f.size / 2])),
            ..SubDir::of(&PREVIEW_IMAGE_INFO)
        })]),
        tag(0x00d0, "VRDOffset", &[Protected(2), Writable("int32u"), DataTag("CanonVRD"), OffsetPair(1)]),
        tag(0x00e0, "SensorInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&SENSOR_INFO)
        })]),
        choice(id(0x4001), &[
            info("ColorData1", &[DataCondition(|cx| cx.count == 582), SubTable(&COLOR_DATA1)]),
            info("ColorData2", &[DataCondition(|cx| cx.count == 653), SubTable(&COLOR_DATA2)]),
            info("ColorData3", &[DataCondition(|cx| cx.count == 796), SubTable(&COLOR_DATA3)]),
            info("ColorData4", &[
                DataCondition(|cx| cx.count == 692 || cx.count == 674 || cx.count == 702 || cx.count == 1227 || cx.count == 1250 || cx.count == 1251 || cx.count == 1337 || cx.count == 1338 || cx.count == 1346),
                SubTable(&COLOR_DATA4),
            ]),
            info("ColorData5", &[DataCondition(|cx| cx.count == 5120), SubTable(&COLOR_DATA5)]),
            info("ColorData6", &[DataCondition(|cx| cx.count == 1273 || cx.count == 1275), SubTable(&COLOR_DATA6)]),
            info("ColorData7", &[
                DataCondition(|cx| cx.count == 1312 || cx.count == 1313 || cx.count == 1316 || cx.count == 1506),
                SubTable(&COLOR_DATA7),
            ]),
            info("ColorData8", &[
                DataCondition(|cx| cx.count == 1560 || cx.count == 1592 || cx.count == 1353 || cx.count == 1602),
                SubTable(&COLOR_DATA8),
            ]),
            info("ColorData9", &[
                DataCondition(|cx| cx.count == 1816 || cx.count == 1820 || cx.count == 1824),
                SubTable(&COLOR_DATA9),
            ]),
            info("ColorData10", &[DataCondition(|cx| cx.count == 2024 || cx.count == 3656), SubTable(&COLOR_DATA10)]),
            info("ColorData11", &[
                DataCondition(|cx| (cx.count == 3973 || cx.count == 3778) && re!(r"^[\x00-\x40]").is_match(cx.data)),
                SubTable(&COLOR_DATA11),
            ]),
            info("ColorData12", &[
                DataCondition(|cx| cx.count == 4528 || cx.count == 3778 || cx.count == 3447),
                SubTable(&COLOR_DATA12),
            ]),
            info("ColorDataUnknown", &[SubTable(&COLOR_DATA_UNKNOWN)]),
        ]),
        tag(0x4002, "CRWParam", &[Unknown, Binary, Format("undef"), Drop(1)]),
        tag(0x4003, "ColorInfo", &[SubTable(&COLOR_INFO)]),
        tag(0x4005, "Flavor", &[Unknown, Binary, Drop(1)]),
        tag(0x4008, "PictureStyleUserDef", &[
            Count(3),
            Writable("int16u"),
            PrintHex,
            PrintConvs(&[Conv::Map(PICTURE_STYLES), Conv::Map(PICTURE_STYLES), Conv::Map(PICTURE_STYLES)]),
        ]),
        tag(0x4009, "PictureStylePC", &[
            Count(3),
            Writable("int16u"),
            PrintHex,
            PrintConvs(&[Conv::Map(PICTURE_STYLES), Conv::Map(PICTURE_STYLES), Conv::Map(PICTURE_STYLES)]),
        ]),
        tag(0x4010, "CustomPictureStyleFileName", &[Writable("string")]),
        tag(0x4013, "AFMicroAdj", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size, 0x2c])),
            ..SubDir::of(&AF_MICRO_ADJ)
        })]),
        choice(id(0x4015), &[
            info("VignettingCorr", &[
                DataCondition(|cx| {
                    cx.data.starts_with("\0") && !re!(r"^(\x00\x00\x00\x00|\x00\x40\xdc\x05)").is_match(cx.data)
                }),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start + 2, &[f.size])),
                    ..SubDir::of(&VIGNETTING_CORR)
                }),
            ]),
            info("VignettingCorrUnknown", &[
                DataCondition(|cx| !cx.data.starts_with("\0\0\0\0")),
                SubTable(&VIGNETTING_CORR_UNKNOWN),
            ]),
        ]),
        tag(0x4016, "VignettingCorr2", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&VIGNETTING_CORR2)
        })]),
        tag(0x4018, "LightingOpt", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&LIGHTING_OPT)
        })]),
        tag(0x4019, "LensInfo", &[SubTable(&LENS_INFO)]),
        tag(0x4020, "AmbienceInfo", &[
            DataCondition(|cx| !cx.data.starts_with("\0\0\0\0")),
            SubDirectory(&SubDir {
                validate: Some(|f| validate(f.data, f.start, &[f.size])),
                ..SubDir::of(&AMBIENCE)
            }),
        ]),
        tag(0x4021, "MultiExp", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&MULTI_EXP)
        })]),
        tag(0x4024, "FilterInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&FILTER_INFO)
        })]),
        tag(0x4025, "HDRInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&HDR_INFO)
        })]),
        tag(0x4026, "LogInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&LOG_INFO)
        })]),
        tag(0x4027, "FirmwareInfo", &[
            DataCondition(|cx| !re!(r"\bEOS M").is_match(cx.model()) && cx.data.starts_with("\x18\0\0\0")),
            SubTable(&FIRMWARE_INFO),
        ]),
        tag(0x4028, "AFConfig", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&AF_CONFIG)
        })]),
        tag(0x402e, "LensCorrectionData2", &[Unknown, Format("int16s")]),
        tag(0x4033, "LensCorrectionData1", &[Unknown, Format("int16s")]),
        tag(0x4035, "LensCorrectionData3", &[Unknown, Format("int16s")]),
        tag(0x403f, "RawBurstModeRoll", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&RAW_BURST_INFO)
        })]),
        tag(0x4045, "LensCorrectionData4", &[Unknown, Format("int16s")]),
        tag(0x4053, "FocusBracketingInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&FOCUS_BRACKETING_INFO)
        })]),
        tag(0x4059, "LevelInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&LEVEL_INFO)
        })]),
    ],
    ..TableDef::new("Canon::Main")
};

/// Measured color levels (MakerNotes tag 0xaa)
pub static MEASURED_COLOR: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(1),
    tags: &[tag(1, "MeasuredRGGB", &[Format("int16u[4]")])],
    ..TableDef::binary_rw("Canon::MeasuredColor")
};

/// Modified information (MakerNotes tag 0xb1)
pub static MODIFIED_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "ModifiedToneCurve", &[PrintMap(&[(0, "Standard"), (1, "Manual"), (2, "Custom")])]),
        tag(2, "ModifiedSharpness", &[Condition(|cx| re!(r"\b(1D|5D)").is_match(cx.model()))]),
        tag(3, "ModifiedSharpnessFreq", &[PrintMap(&[
            (0, "n/a"),
            (1, "Lowest"),
            (2, "Low"),
            (3, "Standard"),
            (4, "High"),
            (5, "Highest"),
        ])]),
        tag(4, "ModifiedSensorRedLevel", &[]),
        tag(5, "ModifiedSensorBlueLevel", &[]),
        tag(6, "ModifiedWhiteBalanceRed", &[]),
        tag(7, "ModifiedWhiteBalanceBlue", &[]),
        tag(8, "ModifiedWhiteBalance", &[PrintMap(CANON_WHITE_BALANCE)]),
        tag(9, "ModifiedColorTemp", &[]),
        tag(10, "ModifiedPictureStyle", &[PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(11, "ModifiedDigitalGain", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
    ],
    ..TableDef::binary_rw("Canon::ModifiedInfo")
};

/// Movie information (MakerNotes tag 0x11)
pub static MOVIE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    format: "int16u",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "FrameRate", &[
            RawConv(|v, _| unless(v == 65535, v)),
            ValueConvInv(|v, _| if v > 65535 { 65535.into() } else { v.clone() }),
        ]),
        tag(2, "FrameCount", &[
            RawConv(|v, _| unless(v == 65535, v)),
            ValueConvInv(|v, _| if v > 65535 { 65535.into() } else { v.clone() }),
        ]),
        tag(4, "FrameCount", &[Format("int32u")]),
        tag(6, "FrameRate", &[
            Format("rational32u"),
            PrintConv(|v, _| int(v * 1000 + 0.5) / 1000),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(106, "Duration", &[
            Format("int32u"),
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| duration(v)),
            PrintConvInv(duration_inv),
        ]),
        tag(108, "AudioBitrate", &[
            Group2("Audio"),
            Format("int32u"),
            PrintConv(|v, _| bitrate(v)),
            PrintConvInv(audio_bitrate_inv),
        ]),
        tag(110, "AudioSampleRate", &[Group2("Audio"), Format("int32u")]),
        tag(112, "AudioChannels", &[Group2("Audio"), Format("int32u")]),
        tag(116, "VideoCodec", &[
            Format("undef[4]"),
            RawConv(|v, _| if byte_order() == "MM" { v.clone() } else { pack!("N", unpack("V", v)) }),
            RawConvInv(|v, _| if byte_order() == "MM" { v.clone() } else { pack!("N", unpack("V", v)) }),
        ]),
    ],
    ..TableDef::binary_rw("Canon::MovieInfo")
};

/// Multi-exposure information (MakerNotes tag 0x4021)
pub static MULTI_EXP: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "MultiExposure", &[PrintMap(&[(0, "Off"), (1, "On"), (2, "On (RAW)")])]),
        tag(2, "MultiExposureControl", &[PrintMap(&[
            (0, "Additive"),
            (1, "Average"),
            (2, "Bright (comparative)"),
            (3, "Dark (comparative)"),
        ])]),
        tag(3, "MultiExposureShots", &[]),
    ],
    ..TableDef::binary_rw("Canon::MultiExp")
};

/// My color mode information (MakerNotes tag 0x1d)
pub static MY_COLORS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(2, "MyColorMode", &[PrintMap(&[
        (0, "Off"),
        (1, "Positive Film"),
        (2, "Light Skin Tone"),
        (3, "Dark Skin Tone"),
        (4, "Vivid Blue"),
        (5, "Vivid Green"),
        (6, "Vivid Red"),
        (7, "Color Accent"),
        (8, "Color Swap"),
        (9, "Custom"),
        (12, "Vivid"),
        (13, "Neutral"),
        (14, "Sepia"),
        (15, "B&W"),
    ])])],
    ..TableDef::binary_rw("Canon::MyColors")
};

/// Picture style tag information for CameraInfo550D.
pub static PS_CONV: Lookup = Lookup {
    numbers: &[(-0x21524111, "n/a")],
    other: Some(|v, _, _| v.clone()),
    ..Lookup::EMPTY
};

/// Picture Style information for various cameras.
pub static PS_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "ContrastStandard", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(4, "SharpnessStandard", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(8, "SaturationStandard", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(12, "ColorToneStandard", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(16, "FilterEffectStandard", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(20, "ToningEffectStandard", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(24, "ContrastPortrait", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(28, "SharpnessPortrait", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(32, "SaturationPortrait", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(36, "ColorTonePortrait", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(40, "FilterEffectPortrait", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(44, "ToningEffectPortrait", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(48, "ContrastLandscape", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(52, "SharpnessLandscape", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(56, "SaturationLandscape", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(60, "ColorToneLandscape", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(64, "FilterEffectLandscape", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(68, "ToningEffectLandscape", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(72, "ContrastNeutral", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(76, "SharpnessNeutral", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(80, "SaturationNeutral", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(84, "ColorToneNeutral", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(88, "FilterEffectNeutral", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(92, "ToningEffectNeutral", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(96, "ContrastFaithful", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(100, "SharpnessFaithful", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(104, "SaturationFaithful", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(108, "ColorToneFaithful", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(112, "FilterEffectFaithful", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(116, "ToningEffectFaithful", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(120, "ContrastMonochrome", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(124, "SharpnessMonochrome", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(128, "SaturationMonochrome", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(132, "ColorToneMonochrome", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(136, "FilterEffectMonochrome", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(140, "ToningEffectMonochrome", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(144, "ContrastUserDef1", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(148, "SharpnessUserDef1", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(152, "SaturationUserDef1", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(156, "ColorToneUserDef1", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(160, "FilterEffectUserDef1", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(164, "ToningEffectUserDef1", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(168, "ContrastUserDef2", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(172, "SharpnessUserDef2", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(176, "SaturationUserDef2", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(180, "ColorToneUserDef2", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(184, "FilterEffectUserDef2", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(188, "ToningEffectUserDef2", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(192, "ContrastUserDef3", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(196, "SharpnessUserDef3", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(200, "SaturationUserDef3", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(204, "ColorToneUserDef3", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(208, "FilterEffectUserDef3", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(212, "ToningEffectUserDef3", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(216, "UserDef1PictureStyle", &[Format("int16u"), PrintMap(USER_DEF_STYLES)]),
        tag(218, "UserDef2PictureStyle", &[Format("int16u"), PrintMap(USER_DEF_STYLES)]),
        tag(220, "UserDef3PictureStyle", &[Format("int16u"), PrintMap(USER_DEF_STYLES)]),
    ],
    ..TableDef::binary_rw("Canon::PSInfo")
};

/// Picture Style information for the 60D, etc.
pub static PS_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "ContrastStandard", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(4, "SharpnessStandard", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(8, "SaturationStandard", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(12, "ColorToneStandard", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(16, "FilterEffectStandard", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(20, "ToningEffectStandard", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(24, "ContrastPortrait", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(28, "SharpnessPortrait", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(32, "SaturationPortrait", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(36, "ColorTonePortrait", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(40, "FilterEffectPortrait", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(44, "ToningEffectPortrait", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(48, "ContrastLandscape", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(52, "SharpnessLandscape", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(56, "SaturationLandscape", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(60, "ColorToneLandscape", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(64, "FilterEffectLandscape", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(68, "ToningEffectLandscape", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(72, "ContrastNeutral", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(76, "SharpnessNeutral", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(80, "SaturationNeutral", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(84, "ColorToneNeutral", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(88, "FilterEffectNeutral", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(92, "ToningEffectNeutral", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(96, "ContrastFaithful", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(100, "SharpnessFaithful", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(104, "SaturationFaithful", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(108, "ColorToneFaithful", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(112, "FilterEffectFaithful", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(116, "ToningEffectFaithful", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(120, "ContrastMonochrome", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(124, "SharpnessMonochrome", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(128, "SaturationMonochrome", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(132, "ColorToneMonochrome", &[Unknown, Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(136, "FilterEffectMonochrome", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(140, "ToningEffectMonochrome", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(144, "ContrastAuto", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(148, "SharpnessAuto", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(152, "SaturationAuto", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(156, "ColorToneAuto", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(160, "FilterEffectAuto", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(164, "ToningEffectAuto", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(168, "ContrastUserDef1", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(172, "SharpnessUserDef1", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(176, "SaturationUserDef1", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(180, "ColorToneUserDef1", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(184, "FilterEffectUserDef1", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(188, "ToningEffectUserDef1", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(192, "ContrastUserDef2", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(196, "SharpnessUserDef2", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(200, "SaturationUserDef2", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(204, "ColorToneUserDef2", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(208, "FilterEffectUserDef2", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(212, "ToningEffectUserDef2", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(216, "ContrastUserDef3", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(220, "SharpnessUserDef3", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(224, "SaturationUserDef3", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(228, "ColorToneUserDef3", &[Format("int32s"), PrintHex, PrintLookup(&PS_CONV)]),
        tag(232, "FilterEffectUserDef3", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(236, "ToningEffectUserDef3", &[
            Format("int32s"),
            PrintHex,
            PrintMap(&[(-0x21524111, "n/a"), (0, "None"), (1, "Sepia"), (2, "Blue"), (3, "Purple"), (4, "Green")]),
        ]),
        tag(240, "UserDef1PictureStyle", &[Format("int16u"), PrintMap(USER_DEF_STYLES)]),
        tag(242, "UserDef2PictureStyle", &[Format("int16u"), PrintMap(USER_DEF_STYLES)]),
        tag(244, "UserDef3PictureStyle", &[Format("int16u"), PrintMap(USER_DEF_STYLES)]),
    ],
    ..TableDef::binary_rw("Canon::PSInfo2")
};

/// Canon panorama information (MakerNotes tag 0x05)
pub static PANORAMA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(2, "PanoramaFrameNumber", &[]),
        tag(5, "PanoramaDirection", &[PrintMap(&[
            (0, "Left to Right"),
            (1, "Right to Left"),
            (2, "Bottom to Top"),
            (3, "Top to Bottom"),
            (4, "2x2 Matrix (Clockwise)"),
        ])]),
    ],
    ..TableDef::binary_rw("Canon::Panorama")
};

/// Preview image information (MakerNotes tag 0xb6) - The 300D writes a 1536x1024 preview image that is accessed
/// through this information - decoded by.
pub static PREVIEW_IMAGE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(1),
    is_offset: &[id(5)],
    tags: &[
        tag(1, "PreviewQuality", &[PrintMap(CANON_QUALITY)]),
        tag(2, "PreviewImageLength", &[
            Protected(2),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(5),
        ]),
        tag(3, "PreviewImageWidth", &[]),
        tag(4, "PreviewImageHeight", &[]),
        tag(5, "PreviewImageStart", &[
            Protected(2),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(2),
            IsOffset,
        ]),
    ],
    ..TableDef::binary_rw("Canon::PreviewImageInfo")
};

/// Color information (MakerNotes tag 0xa0)
pub static PROCESSING: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "ToneCurve", &[PrintMap(&[(0, "Standard"), (1, "Manual"), (2, "Custom")])]),
        tag(2, "Sharpness", &[
            Condition(|cx| !re!(r"\b(20D|350D|REBEL XT|Kiss Digital N)\b").is_match(cx.model())),
            Priority(0),
        ]),
        tag(3, "SharpnessFrequency", &[PrintMap(&[
            (0, "n/a"),
            (1, "Lowest"),
            (2, "Low"),
            (3, "Standard"),
            (4, "High"),
            (5, "Highest"),
        ])]),
        tag(4, "SensorRedLevel", &[]),
        tag(5, "SensorBlueLevel", &[]),
        tag(6, "WhiteBalanceRed", &[]),
        tag(7, "WhiteBalanceBlue", &[]),
        tag(8, "WhiteBalance", &[RawConv(|v, _| unless(v < 0, v)), PrintMap(CANON_WHITE_BALANCE)]),
        tag(9, "ColorTemperature", &[]),
        tag(10, "PictureStyle", &[PrintHex, PrintMap(PICTURE_STYLES)]),
        tag(11, "DigitalGain", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(12, "WBShiftAB", &[]),
        tag(13, "WBShiftGM", &[]),
        tag(14, "UnsharpMaskFineness", &[]),
        tag(15, "UnsharpMaskThreshold", &[]),
    ],
    ..TableDef::binary_rw("Canon::Processing")
};

/// RAW burst mode info (MakerNotes tag 0x403f)
pub static RAW_BURST_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    first_entry: Some(1),
    tags: &[tag(1, "RawBurstImageNum", &[]), tag(2, "RawBurstImageCount", &[])],
    ..TableDef::binary_rw("Canon::RawBurstInfo")
};

/// Sensor information (MakerNotes tag 0xe0)
pub static SENSOR_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16s",
    first_entry: Some(1),
    tags: &[
        tag(1, "SensorWidth", &[]),
        tag(2, "SensorHeight", &[]),
        tag(5, "SensorLeftBorder", &[]),
        tag(6, "SensorTopBorder", &[]),
        tag(7, "SensorRightBorder", &[]),
        tag(8, "SensorBottomBorder", &[]),
        tag(9, "BlackMaskLeftBorder", &[]),
        tag(10, "BlackMaskTopBorder", &[]),
        tag(11, "BlackMaskRightBorder", &[]),
        tag(12, "BlackMaskBottomBorder", &[]),
    ],
    ..TableDef::binary("Canon::SensorInfo")
};

/// Internal serial number information (MakerNotes tag 0x96)
pub static SERIAL_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "InternalSerialNumber2", &[Format("string[9]"), RawConv(|v, _| when(re!(r"^\w{6}").is_match(v), v))]),
        tag(9, "InternalSerialNumber", &[Format("string"), RawConv(|v, _| when(re!(r"^\w{6}").is_match(v), v))]),
    ],
    ..TableDef::binary_rw("Canon::SerialInfo")
};

/// Canon shot information (MakerNotes tag 0x04) BinaryData (keys are indices into the int16s array)
pub static SHOT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    data_members: &[id(19)],
    tags: &[
        tag(1, "AutoISO", &[
            ValueConv(|v, _| exp(v / 32 * LN_2) * 100),
            ValueConvInv(|v, _| 32 * ln(v / 100) / LN_2),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(2, "BaseISO", &[
            Priority(0),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(v / 32 * LN_2) * 100 / 32),
            ValueConvInv(|v, _| 32 * ln(v * 32 / 100) / LN_2),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(3, "MeasuredEV", &[
            ValueConv(|v, _| v / 32 + 5),
            ValueConvInv(|v, _| (v - 5) * 32),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "TargetAperture", &[
            RawConv(|v, _| when(v > 0, v)),
            ValueConv(|v, _| exp(canon_ev(v) * LN_2 / 2)),
            ValueConvInv(|v, _| canon_ev_inv(&(ln(v) * 2 / LN_2))),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(5, "TargetExposureTime", &[
            RawConv(|v, cx| {
                when(v > -1000 && (v.truthy() || re!("(EOS|PowerShot|IXUS|IXY)").is_match(cx.model())), v)
            }),
            ValueConv(|v, _| exp(-canon_ev(v) * LN_2)),
            ValueConvInv(|v, _| canon_ev_inv(&(-ln(v) / LN_2))),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "ExposureCompensation", &[
            ValueConv(|v, _| canon_ev(v)),
            ValueConvInv(|v, _| canon_ev_inv(v)),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(7, "WhiteBalance", &[PrintMap(CANON_WHITE_BALANCE)]),
        tag(8, "SlowShutter", &[PrintMap(&[(-1, "n/a"), (0, "Off"), (1, "Night Scene"), (2, "On"), (3, "None")])]),
        tag(9, "SequenceNumber", &[Description("Shot Number In Continuous Burst")]),
        tag(10, "OpticalZoomCode", &[
            Group2("Camera"),
            PrintConv(|v, _| if v == 8 { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| if re!("(?i)[a-z]").is_match(v) { 8.into() } else { v.clone() }),
        ]),
        tag(12, "CameraTemperature", &[
            Condition(|cx| cx.model().contains("EOS") && !re!("EOS-1DS?$").is_match(cx.model())),
            Group2("Camera"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v - 128),
            ValueConvInv(|v, _| v + 128),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(13, "FlashGuideNumber", &[
            RawConv(|v, _| unless(v == -1, v)),
            ValueConv(|v, _| v / 32),
            ValueConvInv(|v, _| v * 32),
        ]),
        tag(14, "AFPointsInFocus", &[
            Group2("Camera"),
            RawConv(|v, _| unless(v == 0, v)),
            PrintHex,
            PrintMap(&[
                (0x3000, "None (MF)"),
                (0x3001, "Right"),
                (0x3002, "Center"),
                (0x3003, "Center+Right"),
                (0x3004, "Left"),
                (0x3005, "Left+Right"),
                (0x3006, "Left+Center"),
                (0x3007, "All"),
            ]),
        ]),
        tag(15, "FlashExposureComp", &[
            Description("Flash Exposure Compensation"),
            ValueConv(|v, _| canon_ev(v)),
            ValueConvInv(|v, _| canon_ev_inv(v)),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(16, "AutoExposureBracketing", &[PrintMap(&[
            (-1, "On"),
            (0, "Off"),
            (1, "On (shot 1)"),
            (2, "On (shot 2)"),
            (3, "On (shot 3)"),
        ])]),
        tag(17, "AEBBracketValue", &[
            ValueConv(|v, _| canon_ev(v)),
            ValueConvInv(|v, _| canon_ev_inv(v)),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(18, "ControlMode", &[PrintMap(&[
            (0, "n/a"),
            (1, "Camera Local Control"),
            (3, "Computer Remote Control"),
        ])]),
        tag(19, "FocusDistanceUpper", &[
            Format("int16u"),
            DataMember("FocusDistanceUpper"),
            RawConv(|v, cx| {
                cx.set("FocusDistanceUpper", v);
                when(v.truthy(), v)
            }),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(20, "FocusDistanceLower", &[
            Condition(|cx| cx.get("FocusDistanceUpper").truthy()),
            Format("int16u"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| if v > 655.345 { "inf".into() } else { cat![v, " m"] }),
            PrintConvInv(focus_distance_upper_print_inv),
        ]),
        tag(21, "FNumber", &[
            Priority(0),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| exp(canon_ev(v) * LN_2 / 2)),
            ValueConvInv(|v, _| canon_ev_inv(&(ln(v) * 2 / LN_2))),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        choice(id(22), &[
            info("ExposureTime", &[
                Condition(|cx| re!(r"\b(20D|350D|REBEL XT|Kiss Digital N)\b").is_match(cx.model())),
                Priority(0),
                RawConv(|v, cx| when(v.truthy() || cx.get("FILE_TYPE") == "CRW", v)),
                ValueConv(|v, _| exp(-canon_ev(v) * LN_2) * 1000 / 32),
                ValueConvInv(|v, _| canon_ev_inv(&(-ln(v * 32 / 1000) / LN_2))),
                PrintConv(|v, _| print_exposure_time(v)),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
            info("ExposureTime", &[
                Priority(0),
                RawConv(|v, cx| when(v.truthy() || cx.get("FILE_TYPE") == "CRW", v)),
                ValueConv(|v, _| exp(-canon_ev(v) * LN_2)),
                ValueConvInv(|v, _| canon_ev_inv(&(-ln(v) / LN_2))),
                PrintConv(|v, _| print_exposure_time(v)),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
        ]),
        tag(23, "MeasuredEV2", &[
            Description("Measured EV 2"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 8 - 6),
            ValueConvInv(|v, _| int((v + 6) * 8 + 0.5)),
        ]),
        tag(24, "BulbDuration", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(26, "CameraType", &[
            Group2("Camera"),
            PrintMap(&[
                (0, "n/a"),
                (248, "EOS High-end"),
                (250, "Compact"),
                (252, "EOS Mid-range"),
                (255, "DV Camera"),
            ]),
        ]),
        tag(27, "AutoRotate", &[
            RawConv(|v, _| when(v >= 0, v)),
            PrintMap(&[(-1, "n/a"), (0, "None"), (1, "Rotate 90 CW"), (2, "Rotate 180"), (3, "Rotate 270 CW")]),
        ]),
        tag(28, "NDFilter", &[PrintMap(&[(-1, "n/a"), (0, "Off"), (1, "On")])]),
        tag(29, "SelfTimer2", &[
            RawConv(|v, _| when(v >= 0, v)),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
        ]),
        tag(33, "FlashOutput", &[RawConv(|v, cx| {
            when(re!("(PowerShot|IXUS|IXY)").is_match(cx.model()) || v.truthy(), v)
        })]),
    ],
    ..TableDef::binary_rw("Canon::ShotInfo")
};

/// 'skip' atom of Canon MOV videos.
pub static SKIP: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Video"],
    tags: &[key("CNDB", "Unknown_CNDB", &[Unknown, Binary])],
    ..TableDef::new("Canon::Skip")
};

pub static SMART_AUTO_SCENE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(2, "AutoSceneMode", &[PrintMap(&[
            (0, "Default"),
            (1, "Macro"),
            (2, "Person/Face"),
            (4, "Motion"),
            (65535, "n/a"),
        ])]),
        tag(3, "AutoSceneSubject", &[PrintMap(&[
            (0, "Default"),
            (1, "Motion"),
            (3, "Smiling Face"),
            (65535, "n/a"),
        ])]),
        tag(4, "AutoSceneLighting", &[PrintMap(&[(0, "Default"), (1, "Bright"), (3, "Low Light"), (65535, "n/a")])]),
    ],
    ..TableDef::binary_rw("Canon::SmartAutoScene")
};

/// Time information (MakerNotes tag 0x35)
pub static TIME_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Time"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "TimeZone", &[
            PrintConv(|v, _| time_zone(v)),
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
        tag(2, "TimeZoneCity", &[PrintMap(&[
            (0, "n/a"),
            (1, "Chatham Islands"),
            (2, "Wellington"),
            (3, "Solomon Islands"),
            (4, "Sydney"),
            (5, "Adelaide"),
            (6, "Tokyo"),
            (7, "Hong Kong"),
            (8, "Bangkok"),
            (9, "Yangon"),
            (10, "Dhaka"),
            (11, "Kathmandu"),
            (12, "Delhi"),
            (13, "Karachi"),
            (14, "Kabul"),
            (15, "Dubai"),
            (16, "Tehran"),
            (17, "Moscow"),
            (18, "Cairo"),
            (19, "Paris"),
            (20, "London"),
            (21, "Azores"),
            (22, "Fernando de Noronha"),
            (23, "Sao Paulo"),
            (24, "Newfoundland"),
            (25, "Santiago"),
            (26, "Caracas"),
            (27, "New York"),
            (28, "Chicago"),
            (29, "Denver"),
            (30, "Los Angeles"),
            (31, "Anchorage"),
            (32, "Honolulu"),
            (33, "Samoa"),
            (32766, "(not set)"),
        ])]),
        tag(3, "DaylightSavings", &[PrintMap(&[(0, "Off"), (60, "On")])]),
    ],
    ..TableDef::binary_rw("Canon::TimeInfo")
};

/// D30 color information (MakerNotes tag 0x0a)
pub static UNKNOWN_D30: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    tags: &[],
    ..TableDef::binary_rw("Canon::UnknownD30")
};

pub static UNKNOWN_IFD: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[],
    ..TableDef::new("Canon::UnknownIFD")
};

/// Vignetting correction information (MakerNotes tag 0x4015)
pub static VIGNETTING_CORR: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_vignetting_corr),
    write: Some(write_vignetting_corr),
    check: Some(|_, _, _| None),
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    data_members: &[id(0x000c), id(0x0068), id(0x00dc), id(0x0193)],
    more: &[("VARS", Data::Map(&[("IS_BINARY", Data::Int(1))]))],
    tags: &[
        tag(0x0000, "VignettingCorrVersion", &[Format("int8u"), NotWritable]),
        tag(0x0002, "PeripheralLighting", &[PrintMap(OFF_ON)]),
        tag(0x0003, "DistortionCorrection", &[PrintMap(OFF_ON)]),
        tag(0x0004, "ChromaticAberrationCorr", &[PrintMap(OFF_ON)]),
        tag(0x0005, "ChromaticAberrationCorr", &[PrintMap(OFF_ON)]),
        tag(0x0006, "PeripheralLightingValue", &[]),
        tag(0x0009, "DistortionCorrectionValue", &[]),
        tag(0x000b, "OriginalImageWidth", &[]),
        tag(0x000c, "OriginalImageHeight", &[Hook(|cx| move_to_curve(cx, 0, 104))]),
        tag(0x0068, "VignettingCorrParams", &[
            FormatOf("int16s", |cx| curve_len(cx, 0)),
            Count(16),
            Hook(|cx| move_to_curve(cx, 1, 220)),
            RawConv(|v, cx| curve(v, cx, 0)),
        ]),
        tag(0x00dc, "DistortionCorrAxis", &[
            FormatOf("int16s", |cx| curve_len(cx, 1)),
            Count(15),
            Hook(|cx| move_to_curve(cx, 2, 403)),
            RawConv(|v, cx| curve(v, cx, 1)),
        ]),
        tag(0x0193, "DistortionCorrParams", &[
            FormatOf("int16s", |cx| curve_len(cx, 2)),
            Count(16),
            RawConv(|v, cx| curve(v, cx, 2)),
        ]),
    ],
    ..TableDef::new("Canon::VignettingCorr")
};

/// More Vignetting correction information (MakerNotes tag 0x4016)
pub static VIGNETTING_CORR2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(5, "PeripheralLightingSetting", &[PrintMap(OFF_ON)]),
        tag(6, "ChromaticAberrationSetting", &[PrintMap(OFF_ON)]),
        tag(7, "DistortionCorrectionSetting", &[PrintMap(OFF_ON)]),
        tag(9, "DigitalLensOptimizerSetting", &[PrintMap(OFF_ON)]),
    ],
    ..TableDef::binary_rw("Canon::VignettingCorr2")
};

pub static VIGNETTING_CORR_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_vignetting_corr),
    write: Some(write_vignetting_corr),
    check: Some(|_, _, _| None),
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    data_members: &[id(0x0000), id(0x0066), id(0x00da), id(0x0191), id(0x01ce)],
    more: &[("VARS", Data::Map(&[("IS_BINARY", Data::Int(1))]))],
    tags: &[
        tag(0x0000, "VignettingCorrVersion", &[Format("int8u"), NotWritable, Hook(|cx| move_to_curve(cx, 0, 102))]),
        tag(0x0066, "VignettingCorrParams", &[
            FormatOf("int16s", |cx| curve_len(cx, 0)),
            Count(17),
            Hook(|cx| move_to_curve(cx, 1, 218)),
            RawConv(|v, cx| curve(v, cx, 0)),
        ]),
        tag(0x00da, "DistortionCorrAxis", &[
            FormatOf("int16s", |cx| curve_len(cx, 1)),
            Count(16),
            Hook(|cx| move_to_curve(cx, 2, 401)),
            RawConv(|v, cx| curve(v, cx, 1)),
        ]),
        tag(0x0191, "DistortionCorrParams", &[
            FormatOf("int16s", |cx| curve_len(cx, 2)),
            Count(17),
            Hook(|cx| move_to_curve(cx, 3, 462)),
            RawConv(|v, cx| curve(v, cx, 2)),
        ]),
        tag(0x01ce, "DistortionCorrParams2", &[
            FormatOf("int16s", |cx| curve_len(cx, 3)),
            Count(17),
            RawConv(|v, cx| curve(v, cx, 3)),
        ]),
    ],
    ..TableDef::new("Canon::VignettingCorrUnknown")
};

/// G9 white balance information (MakerNotes tag 0x29)
pub static WB_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(2, "WB_GRBGLevelsAuto", &[Format("int32s[4]")]),
        tag(10, "WB_GRBGLevelsDaylight", &[Format("int32s[4]")]),
        tag(18, "WB_GRBGLevelsCloudy", &[Format("int32s[4]")]),
        tag(26, "WB_GRBGLevelsTungsten", &[Format("int32s[4]")]),
        tag(34, "WB_GRBGLevelsFluorescent", &[Format("int32s[4]")]),
        tag(42, "WB_GRBGLevelsFluorHigh", &[Format("int32s[4]")]),
        tag(50, "WB_GRBGLevelsFlash", &[Format("int32s[4]")]),
        tag(58, "WB_GRBGLevelsUnderwater", &[Format("int32s[4]")]),
        tag(66, "WB_GRBGLevelsCustom1", &[Format("int32s[4]")]),
        tag(74, "WB_GRBGLevelsCustom2", &[Format("int32s[4]")]),
    ],
    ..TableDef::binary_rw("Canon::WBInfo")
};

/// Canon UUID atoms.
pub static UUID: TableDef = TableDef {
    groups: ["MakerNotes", "Canon", "Video"],
    write: Some(write_quicktime),
    tags: &[
        key("CCTP", "CanonCCTP", &[SubDirectory(&SubDir { start: Some(Start::At(12)), ..SubDir::of(&CCTP) })]),
        key("CMT1", "IFD0", &[
            SubDirectory(&SubDir { process: Some(process_exif), write: Some(write_tiff), ..SubDir::of(&exif::MAIN) }),
            PreservePadding,
        ]),
        key("CMT2", "ExifIFD", &[
            SubDirectory(&SubDir { process: Some(process_exif), write: Some(write_tiff), ..SubDir::of(&exif::MAIN) }),
            PreservePadding,
        ]),
        key("CMT3", "MakerNoteCanon", &[
            MakerNotes,
            Writable("undef"),
            SubDirectory(&SubDir {
                dir_name: "MakerNotes",
                process: Some(process_cmt3),
                write: Some(write_tiff),
                ..SubDir::of(&MAIN)
            }),
            PreservePadding,
        ]),
        key("CMT4", "GPSInfo", &[
            SubDirectory(&SubDir {
                dir_name: "GPS",
                process: Some(process_exif),
                write: Some(write_tiff),
                ..SubDir::of(&gps::MAIN)
            }),
            PreservePadding,
        ]),
        key("CNCV", "CompressorVersion", &[RawConv(|v, cx| {
            if let Some(c) = re!(r"(?i)^Canon(\w{3})").captures(v) {
                cx.override_file_type(&c[1].to_text(), None, None);
            }
            v.clone()
        })]),
        key("CNOP", "CanonCNOP", &[SubTable(&CNOP)]),
        key("CNTH", "CanonCNTH", &[SubTable(&CNTH)]),
        key("THMB", "ThumbnailImage", &[
            Group2("Preview"),
            Binary,
            PreservePadding,
            RawConv(|v, _| v.substr_from(16)),
        ]),
    ],
    ..TableDef::new("Canon::uuid")
};

/// Canon top-level uuid atoms.
pub static UUID2: TableDef = TableDef {
    write: Some(write_quicktime),
    tags: &[key("CNOP", "CanonVRD", &[
        SubDirectory(&SubDir { write: Some(write_canon_dr4), ..SubDir::of(&canon_vrd::MAIN) }),
        PreservePadding,
    ])],
    ..TableDef::new("Canon::uuid2")
};

fn focus_distance_upper_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = re!(" ?m$").replace(v, "");
    if let Some(v) = float(&v) { v } else { 655.35.into() }
}

fn time_stamp_raw(v: &Value, _: &mut Cx<'_>) -> Value {
    let items = v.words();
    when((items[0].truthy() || items[1].truthy()) && items[2] < 1000, v)
}

fn time_stamp_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let a = v.words();
    unix_time_digits(&a[0] + &a[1] * 65536 + &a[2] / 1000, false, 3)
}

fn time_stamp_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let t = get_unix_time(v, false);
    if t.is_undef() {
        return Undef;
    }
    let s = int(&t);
    let mut ms = int((t - &s) * 1000 + 0.5);
    if ms > 999 {
        ms = 999.into();
    }
    list![&s & 0xffff, &s >> 16, &ms].join(" ")
}

fn lens_serial_number_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut v = v.clone();
    if v.len() < 10 {
        v = cat![repeat("0", (Value::from(10) - Value::from(v.len())).to_int()), v];
    }
    pack!("H*", v)
}

fn camera_color_calibration01_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = re!(r"\s+").replace_all(v, " ");
    v.tr("()K", "", "d")
}

fn flash_output_print(v: &Value, _: &mut Cx<'_>) -> Value {
    if v == 255 { "Strobe or Misfire".into() } else { sprintf!("%.0f%%", v * 100) }
}

fn flash_output_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"^(\d(\.?\d*))").captures(v) { &c[1] / 100 } else { 255.into() }
}

fn flash_battery_level_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if re!(r"(?i)^(\d+\.\d+)\s*V?$").is_match(v) { int(v * 186 / 5 + 0.5) } else { 0.into() }
}

/// DPP shows "On" for any value except 0xffff when bit 0x08 is set.
fn intelligent_contrast(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if inverse {
        let number = re!("(?i)(0x[0-9a-f]+)").find(v, 1);
        return if number.is_defined() { number } else { re!(r"(\d+)").find(v, 1) };
    }
    sprintf!(if (v & 0x08).truthy() { "On (0x%.2x)" } else { "Off (0x%.2x)" }, v)
}

/// Some bits of the directory number are missing if it is less than 100. This repairs the damage as best we can.
fn file_number(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut directory = ((v & 0xffc00) >> 10).to_int();
    while directory < 100 {
        directory += 0x40;
    }
    ((v & 0x3ff) << 4) + directory * 10000 + ((v >> 20) & 0x0f)
}

/// Where the serial number of the lens is depends on the camera.
fn lens_info_layout(cx: &mut Cx<'_>) {
    let (data, pos) = (cx.data, cx.pos);
    cx.set("LensInfoSerial", Value::bool(data.substr(pos, 4) != "\0\0\0\0"));
    let is_second = data.len() as i64 >= pos + 18
        && data.substr(pos + 7, 2) == "\0\0"
        && data.substr(pos + 12, 6) != "\0\0\0\0\0\0";
    cx.set("LensInfoLayout2", Value::bool(is_second));
}

/// "1.01 rev 4.00" for the number 0x01014000.
fn firmware_revision(v: &Value, _: &mut Cx<'_>) -> Value {
    let [release, v1, v2, r1, r2] = re!(r"^(.)(.)(..)0?(.+)(..)$").groups(sprintf!("%.8x", v)).array();
    let release = match &release.to_text()[..] {
        "a" => "Alpha ".into(),
        "b" => "Beta ".into(),
        "0" => "".into(),
        other => format!("Unknown({other}) "),
    };
    cat![release, v1, ".", v2, " rev ", r1, ".", r2]
}

/// The number of seconds of "1:02:03" or "3.5 s".
fn duration_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let parts = re!(r"\d+(?:\.\d*)?").find_all(v).reversed();
    let mut seconds = parts[0].truthy_or(0);
    if parts.len() > 1 {
        seconds += &parts[1] * 60;
    }
    if parts.len() > 2 {
        seconds += &parts[2] * 3600;
    }
    seconds
}

/// The number of bits per second of "1.4 Mbps".
fn audio_bitrate_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let Some(c) = re!(r"^(\d+(?:\.\d*)?) ?([kMG]?bps)?$").captures(v) else { return Undef };
    let factor = match c[2].truthy_or("").to_text().as_bytes().first() {
        Some(b'k') => 1000,
        Some(b'M') => 1_000_000,
        Some(b'G') => 1_000_000_000,
        _ => 1,
    };
    &c[1] * factor
}
