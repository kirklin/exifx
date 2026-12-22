// SPDX-License-Identifier: GPL-3.0-or-later
//! Sony EXIF Maker Notes tags.

use super::{minolta_raw, print_date, print_im, sony_idc, Cx};
use super::def::{choice, id, info, key, tag, Base, Conv, Data, Lookup, Names, Start, SubDir, TableDef};
use super::def::Attr::*;
use super::minolta::{self, logarithmic, metering_image, tiff_metering_image};
use crate::engine::ExifTool;
use crate::engine::modules::require;
use crate::formats::exif::{convert_fraction, exif_date, print_exposure_time, print_f_number};
use crate::formats::gps::{convert_time_stamp, print_time_stamp, to_degrees, to_dms, DmsFormat};
use crate::formats::sony::{
    conv_inv_lens_spec, conv_lens_spec, conv_meter, decipher, print_inv_lens_spec, print_lens_spec, process_enciphered,
    process_more_info, process_rtmd, process_sony_pic, process_sr2, process_srf, read_hidden_data, write_enciphered,
    write_more_info, write_sr2,
};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Sony E-mount lenses.
pub static SONY_LENS_TYPES2: Lookup = Lookup {
    numbers: &[
        (0, "Unknown E-mount lens or other lens"),
        (1, "Sony LA-EA1 or Sigma MC-11 Adapter"),
        (2, "Sony LA-EA2 Adapter"),
        (3, "Sony LA-EA3 Adapter"),
        (6, "Sony LA-EA4 Adapter"),
        (7, "Sony LA-EA5 Adapter"),
        (8, "7artisans 135mm F1.8"),
        (13, "Samyang AF 35-150mm F2-2.8"),
        (17, "Samyang RS 21mm F3.5"),
        (18, "Samyang RS 28mm F3.5"),
        (19, "Samyang RS 32mm F2.8"),
        (20, "Samyang AF 35mm F1.4 P FE"),
        (21, "Samyang AF 14-24mm F2.8"),
        (22, "Samyang AF 24-60mm F2.8"),
        (24, "Samyang AF 85mm F1.8 P FE"),
        (25, "Samyang AF 60-180mm F2.8"),
        (44, "Metabones Canon EF Smart Adapter"),
        (78, "Metabones Canon EF Smart Adapter Mark III or Other Adapter"),
        (184, "Metabones Canon EF Speed Booster Ultra"),
        (234, "Metabones Canon EF Smart Adapter Mark IV"),
        (239, "Metabones Canon EF Speed Booster"),
        (24593, "LA-EA4r MonsterAdapter"),
        (32784, "Sony E 16mm F2.8"),
        (32785, "Sony E 18-55mm F3.5-5.6 OSS"),
        (32786, "Sony E 55-210mm F4.5-6.3 OSS"),
        (32787, "Sony E 18-200mm F3.5-6.3 OSS"),
        (32788, "Sony E 30mm F3.5 Macro"),
        (32789, "Sony E 24mm F1.8 ZA or Samyang AF 50mm F1.4"),
        (32790, "Sony E 50mm F1.8 OSS or Samyang AF 14mm F2.8"),
        (32791, "Sony E 16-70mm F4 ZA OSS"),
        (32792, "Sony E 10-18mm F4 OSS"),
        (32793, "Sony E PZ 16-50mm F3.5-5.6 OSS"),
        (32794, "Sony FE 35mm F2.8 ZA or Samyang Lens"),
        (32795, "Sony FE 24-70mm F4 ZA OSS"),
        (32796, "Sony FE 85mm F1.8 or Viltrox PFU RBMH 85mm F1.8"),
        (32797, "Sony E 18-200mm F3.5-6.3 OSS LE"),
        (32798, "Sony E 20mm F2.8"),
        (32799, "Sony E 35mm F1.8 OSS"),
        (32800, "Sony E PZ 18-105mm F4 G OSS"),
        (32801, "Sony FE 12-24mm F4 G"),
        (32802, "Sony FE 90mm F2.8 Macro G OSS"),
        (32803, "Sony E 18-50mm F4-5.6"),
        (32804, "Sony FE 24mm F1.4 GM"),
        (32805, "Sony FE 24-105mm F4 G OSS"),
        (32807, "Sony E PZ 18-200mm F3.5-6.3 OSS"),
        (32808, "Sony FE 55mm F1.8 ZA"),
        (32810, "Sony FE 70-200mm F4 G OSS"),
        (32811, "Sony FE 16-35mm F4 ZA OSS"),
        (32812, "Sony FE 50mm F2.8 Macro"),
        (32813, "Sony FE 28-70mm F3.5-5.6 OSS"),
        (32814, "Sony FE 35mm F1.4 ZA"),
        (32815, "Sony FE 24-240mm F3.5-6.3 OSS"),
        (32816, "Sony FE 28mm F2"),
        (32817, "Sony FE PZ 28-135mm F4 G OSS"),
        (32819, "Sony FE 100mm F2.8 STF GM OSS"),
        (32820, "Sony E PZ 18-110mm F4 G OSS"),
        (32821, "Sony FE 24-70mm F2.8 GM"),
        (32822, "Sony FE 50mm F1.4 ZA"),
        (32823, "Sony FE 85mm F1.4 GM or Samyang AF 85mm F1.4"),
        (32824, "Sony FE 50mm F1.8"),
        (32826, "Sony FE 21mm F2.8 (SEL28F20 + SEL075UWC)"),
        (32827, "Sony FE 16mm F3.5 Fisheye (SEL28F20 + SEL057FEC)"),
        (32828, "Sony FE 70-300mm F4.5-5.6 G OSS"),
        (32829, "Sony FE 100-400mm F4.5-5.6 GM OSS"),
        (32830, "Sony FE 70-200mm F2.8 GM OSS"),
        (32831, "Sony FE 16-35mm F2.8 GM"),
        (32848, "Sony FE 400mm F2.8 GM OSS"),
        (32849, "Sony E 18-135mm F3.5-5.6 OSS"),
        (32850, "Sony FE 135mm F1.8 GM"),
        (32851, "Sony FE 200-600mm F5.6-6.3 G OSS"),
        (32852, "Sony FE 600mm F4 GM OSS"),
        (32853, "Sony E 16-55mm F2.8 G"),
        (32854, "Sony E 70-350mm F4.5-6.3 G OSS"),
        (32855, "Sony FE C 16-35mm T3.1 G"),
        (32858, "Sony FE 35mm F1.8"),
        (32859, "Sony FE 20mm F1.8 G"),
        (32860, "Sony FE 12-24mm F2.8 GM"),
        (32862, "Sony FE 50mm F1.2 GM"),
        (32863, "Sony FE 14mm F1.8 GM"),
        (32864, "Sony FE 28-60mm F4-5.6"),
        (32865, "Sony FE 35mm F1.4 GM"),
        (32866, "Sony FE 24mm F2.8 G"),
        (32867, "Sony FE 40mm F2.5 G"),
        (32868, "Sony FE 50mm F2.5 G"),
        (32871, "Sony FE PZ 16-35mm F4 G"),
        (32873, "Sony E PZ 10-20mm F4 G"),
        (32874, "Sony FE 70-200mm F2.8 GM OSS II"),
        (32875, "Sony FE 24-70mm F2.8 GM II"),
        (32876, "Sony E 11mm F1.8"),
        (32877, "Sony E 15mm F1.4 G"),
        (32878, "Sony FE 20-70mm F4 G"),
        (32879, "Sony FE 50mm F1.4 GM"),
        (32880, "Sony FE 16mm F1.8 G"),
        (32881, "Sony FE 24-50mm F2.8 G"),
        (32882, "Sony FE 16-25mm F2.8 G"),
        (32884, "Sony FE 70-200mm F4 Macro G OSS II"),
        (32885, "Sony FE 16-35mm F2.8 GM II"),
        (32886, "Sony FE 300mm F2.8 GM OSS"),
        (32887, "Sony E PZ 16-50mm F3.5-5.6 OSS II"),
        (32888, "Sony FE 85mm F1.4 GM II"),
        (32889, "Sony FE 28-70mm F2 GM"),
        (32890, "Sony FE 400-800mm F6.3-8 G OSS"),
        (32891, "Sony FE 50-150mm F2 GM"),
        (32892, "Sony FE 8-14mm F3.5 Fisheye G"),
        (32893, "Sony FE 100mm F2.8 Macro GM OSS"),
        (32894, "Sony FE 100-400mm F5.6-8 OSS"),
        (32895, "Sony FE 100-400mm F4.5 GM OSS"),
        (32897, "Sony FE 400mm F4.5 GM OSS"),
        (32898, "Sony FE 600mm F6.3 GM OSS"),
        (33072, "Sony FE 70-200mm F2.8 GM OSS + 1.4X Teleconverter"),
        (33073, "Sony FE 70-200mm F2.8 GM OSS + 2X Teleconverter"),
        (33076, "Sony FE 100mm F2.8 STF GM OSS (macro mode)"),
        (33077, "Sony FE 100-400mm F4.5-5.6 GM OSS + 1.4X Teleconverter"),
        (33078, "Sony FE 100-400mm F4.5-5.6 GM OSS + 2X Teleconverter"),
        (33079, "Sony FE 400mm F2.8 GM OSS + 1.4X Teleconverter"),
        (33080, "Sony FE 400mm F2.8 GM OSS + 2X Teleconverter"),
        (33081, "Sony FE 200-600mm F5.6-6.3 G OSS + 1.4X Teleconverter"),
        (33082, "Sony FE 200-600mm F5.6-6.3 G OSS + 2X Teleconverter"),
        (33083, "Sony FE 600mm F4 GM OSS + 1.4X Teleconverter"),
        (33084, "Sony FE 600mm F4 GM OSS + 2X Teleconverter"),
        (33085, "Sony FE 70-200mm F2.8 GM OSS II + 1.4X Teleconverter"),
        (33086, "Sony FE 70-200mm F2.8 GM OSS II + 2X Teleconverter"),
        (33087, "Sony FE 70-200mm F4 Macro G OSS II + 1.4X Teleconverter"),
        (33088, "Sony FE 70-200mm F4 Macro G OSS II + 2X Teleconverter"),
        (33089, "Sony FE 300mm F2.8 GM OSS + 1.4X Teleconverter"),
        (33090, "Sony FE 300mm F2.8 GM OSS + 2X Teleconverter"),
        (33091, "Sony FE 400-800mm F6.3-8 G OSS + 1.4X Teleconverter"),
        (33092, "Sony FE 400-800mm F6.3-8 G OSS + 2X Teleconverter"),
        (33093, "Sony FE 100mm F2.8 Macro GM OSS + 1.4X Teleconverter"),
        (33094, "Sony FE 100mm F2.8 Macro GM OSS + 2X Teleconverter"),
        (33095, "Sony FE 100-400mm F4.5 GM OSS + 1.4X Teleconverter"),
        (33096, "Sony FE 100-400mm F4.5 GM OSS + 2X Teleconverter"),
        (33097, "Sony FE 100-400mm F5.6-8 OSS + 1.4X Teleconverter"),
        (33098, "Sony FE 100-400mm F5.6-8 OSS + 2X Teleconverter"),
        (33099, "Sony FE 400mm F4.5 GM OSS + 1.4X Teleconverter"),
        (33100, "Sony FE 400mm F4.5 GM OSS + 2X Teleconverter"),
        (33101, "Sony FE 600mm F6.3 GM OSS + 1.4X Teleconverter"),
        (33102, "Sony FE 600mm F6.3 GM OSS + 2X Teleconverter"),
        (49201, "Zeiss Touit 12mm F2.8 or other Touit lens"),
        (49202, "Zeiss Touit 32mm F1.8"),
        (49203, "Zeiss Touit 50mm F2.8 Macro"),
        (49216, "Zeiss Batis 25mm F2"),
        (49217, "Zeiss Batis 85mm F1.8"),
        (49218, "Zeiss Batis 18mm F2.8"),
        (49219, "Zeiss Batis 135mm F2.8"),
        (49220, "Zeiss Batis 40mm F2 CF"),
        (49232, "Zeiss Loxia 50mm F2"),
        (49233, "Zeiss Loxia 35mm F2"),
        (49234, "Zeiss Loxia 21mm F2.8"),
        (49235, "Zeiss Loxia 85mm F2.4"),
        (49236, "Zeiss Loxia 25mm F2.4"),
        (49456, "Tamron E 18-200mm F3.5-6.3 Di III VC"),
        (49457, "Tamron 28-75mm F2.8 Di III RXD"),
        (49458, "Tamron 17-28mm F2.8 Di III RXD"),
        (49459, "Tamron 35mm F2.8 Di III OSD M1:2"),
        (49460, "Tamron 24mm F2.8 Di III OSD M1:2"),
        (49461, "Tamron 20mm F2.8 Di III OSD M1:2"),
        (49462, "Tamron 70-180mm F2.8 Di III VXD"),
        (49463, "Tamron 28-200mm F2.8-5.6 Di III RXD"),
        (49464, "Tamron 70-300mm F4.5-6.3 Di III RXD"),
        (49465, "Tamron 17-70mm F2.8 Di III-A VC RXD"),
        (49466, "Tamron 150-500mm F5-6.7 Di III VC VXD"),
        (49467, "Tamron 11-20mm F2.8 Di III-A RXD"),
        (49468, "Tamron 18-300mm F3.5-6.3 Di III-A VC VXD"),
        (49469, "Tamron 35-150mm F2-F2.8 Di III VXD"),
        (49470, "Tamron 28-75mm F2.8 Di III VXD G2"),
        (49471, "Tamron 50-400mm F4.5-6.3 Di III VC VXD"),
        (49472, "Tamron 20-40mm F2.8 Di III VXD"),
        (49473, "Tamron 17-50mm F4 Di III VXD or Tokina or Viltrox lens"),
        (49474, "Tamron 70-180mm F2.8 Di III VXD G2 or Viltrox lens"),
        (49475, "Tamron 50-300mm F4.5-6.3 Di III VC VXD"),
        (49476, "Tamron 28-300mm F4-7.1 Di III VC VXD"),
        (49477, "Tamron 90mm F2.8 Di III Macro VXD"),
        (49478, "Tamron 16-30mm F2.8 Di III VXD G2"),
        (49479, "Tamron 25-200mm F2.8-5.6 Di III VXD G2"),
        (49480, "Tamron 35-100mm F2.8 Di III VXD"),
        (49481, "Tamron 12-20mm F2.8"),
        (49482, "Tamron 16-50mm F2.8 A"),
        (49712, "Tokina FiRIN 20mm F2 FE AF"),
        (49713, "Tokina FiRIN 100mm F2.8 FE MACRO"),
        (49714, "Tokina atx-m 11-18mm F2.8 E"),
        (50480, "Sigma 30mm F1.4 DC DN | C"),
        (50481, "Sigma 50mm F1.4 DG HSM | A"),
        (50482, "Sigma 18-300mm F3.5-6.3 DC MACRO OS HSM | C + MC-11"),
        (50483, "Sigma 18-35mm F1.8 DC HSM | A + MC-11"),
        (50484, "Sigma 24-35mm F2 DG HSM | A + MC-11"),
        (50485, "Sigma 24mm F1.4 DG HSM | A + MC-11"),
        (50486, "Sigma 150-600mm F5-6.3 DG OS HSM | C + MC-11"),
        (50487, "Sigma 20mm F1.4 DG HSM | A + MC-11"),
        (50488, "Sigma 35mm F1.4 DG HSM | A"),
        (50489, "Sigma 150-600mm F5-6.3 DG OS HSM | S + MC-11"),
        (50490, "Sigma 120-300mm F2.8 DG OS HSM | S + MC-11"),
        (50492, "Sigma 24-105mm F4 DG OS HSM | A + MC-11"),
        (50493, "Sigma 17-70mm F2.8-4 DC MACRO OS HSM | C + MC-11"),
        (50495, "Sigma 50-100mm F1.8 DC HSM | A + MC-11"),
        (50499, "Sigma 85mm F1.4 DG HSM | A"),
        (50501, "Sigma 100-400mm F5-6.3 DG OS HSM | C + MC-11"),
        (50503, "Sigma 16mm F1.4 DC DN | C"),
        (50507, "Sigma 105mm F1.4 DG HSM | A"),
        (50508, "Sigma 56mm F1.4 DC DN | C"),
        (50512, "Sigma 70-200mm F2.8 DG OS HSM | S + MC-11"),
        (50513, "Sigma 70mm F2.8 DG MACRO | A"),
        (50514, "Sigma 45mm F2.8 DG DN | C"),
        (50515, "Sigma 35mm F1.2 DG DN | A"),
        (50516, "Sigma 14-24mm F2.8 DG DN | A"),
        (50517, "Sigma 24-70mm F2.8 DG DN | A"),
        (50518, "Sigma 100-400mm F5-6.3 DG DN OS | C"),
        (50521, "Sigma 85mm F1.4 DG DN | A"),
        (50522, "Sigma 105mm F2.8 DG DN MACRO | A"),
        (50523, "Sigma 65mm F2 DG DN | C"),
        (50524, "Sigma 35mm F2 DG DN | C"),
        (50525, "Sigma 24mm F3.5 DG DN | C"),
        (50526, "Sigma 28-70mm F2.8 DG DN | C"),
        (50527, "Sigma 150-600mm F5-6.3 DG DN OS | S"),
        (50528, "Sigma 35mm F1.4 DG DN | A"),
        (50529, "Sigma 90mm F2.8 DG DN | C"),
        (50530, "Sigma 24mm F2 DG DN | C"),
        (50531, "Sigma 18-50mm F2.8 DC DN | C"),
        (50532, "Sigma 20mm F2 DG DN | C"),
        (50533, "Sigma 16-28mm F2.8 DG DN | C"),
        (50534, "Sigma 20mm F1.4 DG DN | A"),
        (50535, "Sigma 24mm F1.4 DG DN | A"),
        (50536, "Sigma 60-600mm F4.5-6.3 DG DN OS | S"),
        (50537, "Sigma 50mm F2 DG DN | C"),
        (50538, "Sigma 17mm F4 DG DN | C"),
        (50539, "Sigma 50mm F1.4 DG DN | A"),
        (50540, "Sigma 14mm F1.4 DG DN | A"),
        (50543, "Sigma 70-200mm F2.8 DG DN OS | S"),
        (50544, "Sigma 23mm F1.4 DC DN | C"),
        (50545, "Sigma 24-70mm F2.8 DG DN II | A"),
        (50546, "Sigma 500mm F5.6 DG DN OS | S"),
        (50547, "Sigma 10-18mm F2.8 DC DN | C"),
        (50548, "Sigma 15mm F1.4 DG DN DIAGONAL FISHEYE | A"),
        (50549, "Sigma 50mm F1.2 DG DN | A"),
        (50550, "Sigma 28-105mm F2.8 DG DN | A"),
        (50551, "Sigma 28-45mm F1.8 DG DN | A"),
        (50552, "Sigma 35mm F1.2 DG II | A"),
        (50553, "Sigma 300-600mm F4 DG OS | S"),
        (50554, "Sigma 16-300mm F3.5-6.7 DC OS | C"),
        (50555, "Sigma 12mm F1.4 DC | C"),
        (50556, "Sigma 17-40mm F1.8 DC | A"),
        (50557, "Sigma 200mm F2 DG OS | S"),
        (50558, "Sigma 20-200mm F3.5-6.3 DG | C"),
        (50559, "Sigma 135mm F1.4 DG | A"),
        (50561, "Sigma 85mm F1.2 DG | A"),
        (50562, "Sigma 20-60mm F2.8-4 DG | C"),
        (50563, "Sigma 35mm F1.4 DG II | A"),
        (50564, "Sigma 15mm F1.4 DC | C"),
        (50569, "Sigma 50-120mm F2.8 DC OS | C"),
        (50992, "Voigtlander SUPER WIDE-HELIAR 15mm F4.5 III"),
        (50993, "Voigtlander HELIAR-HYPER WIDE 10mm F5.6"),
        (50994, "Voigtlander ULTRA WIDE-HELIAR 12mm F5.6 III"),
        (50995, "Voigtlander MACRO APO-LANTHAR 65mm F2 Aspherical"),
        (50996, "Voigtlander NOKTON 40mm F1.2 Aspherical"),
        (50997, "Voigtlander NOKTON classic 35mm F1.4"),
        (50998, "Voigtlander MACRO APO-LANTHAR 110mm F2.5"),
        (50999, "Voigtlander COLOR-SKOPAR 21mm F3.5 Aspherical"),
        (51000, "Voigtlander NOKTON 50mm F1.2 Aspherical"),
        (51001, "Voigtlander NOKTON 21mm F1.4 Aspherical"),
        (51002, "Voigtlander APO-LANTHAR 50mm F2 Aspherical"),
        (51003, "Voigtlander NOKTON 35mm F1.2 Aspherical SE"),
        (51006, "Voigtlander APO-LANTHAR 35mm F2 Aspherical"),
        (51007, "Voigtlander NOKTON 50mm F1 Aspherical"),
        (51008, "Voigtlander NOKTON 75mm F1.5 Aspherical"),
        (51009, "Voigtlander NOKTON 28mm F1.5 Aspherical"),
        (51011, "Voigtlander APO-LANTHAR 28mm F2 Aspherical"),
        (51072, "ZEISS Otus ML 50mm F1.4"),
        (51073, "ZEISS Otus ML 85mm F1.4"),
        (51504, "Samyang AF 50mm F1.4"),
        (51505, "Samyang AF 14mm F2.8 or Samyang AF 35mm F2.8"),
        (51507, "Samyang AF 35mm F1.4"),
        (51508, "Samyang AF 45mm F1.8"),
        (51510, "Samyang AF 18mm F2.8 or Samyang AF 35mm F1.8"),
        (51512, "Samyang AF 75mm F1.8"),
        (51513, "Samyang AF 35mm F1.8"),
        (51514, "Samyang AF 24mm F1.8"),
        (51515, "Samyang AF 12mm F2.0"),
        (51516, "Samyang AF 24-70mm F2.8"),
        (51517, "Samyang AF 50mm F1.4 II"),
        (51518, "Samyang AF 135mm F1.8"),
        (61569, "LAOWA FFII 10mm F2.8 C&D Dreamer"),
        (61572, "LAOWA FFII 12mm F2.8 C&D Dreamer"),
        (61600, "Thypoch AF 24-50mm F2.8 FE or SIRUI 85mm F1.4 FE"),
        (61601, "SIRUI 35mm F1.4 FE"),
        (61760, "Viltrox 135mm F1.8 FE LAB"),
        (61761, "Viltrox 28mm F4.5 FE"),
        (61762, "Viltrox 35mm F1.2 FE LAB"),
        (61763, "Viltrox 85mm F1.4 FE Pro"),
        (61764, "Viltrox 26mm F2.8 FE EVO"),
        (61766, "Viltrox 40mm F2.5 FE Air"),
        (61767, "Viltrox 50mm F2.0 FE Air"),
        (61768, "Viltrox 25mm F1.7 E Air"),
        (61776, "Viltrox 50mm F1.4 FE Pro"),
        (61777, "Viltrox 9mm F2.8 E Air"),
        (61778, "Viltrox 14mm F4.0 FE Air"),
        (61779, "Viltrox 56mm F1.2 E Pro"),
        (61780, "Viltrox 85mm F2.0 FE EVO"),
        (61781, "Viltrox 55mm F1.8 FE EVO"),
        (61783, "Viltrox 15mm F1.7 E Air"),
        (61785, "Viltrox 90mm F2.2 E EVO"),
        (61789, "Viltrox 35mm F1.8 II FE EVO"),
    ],
    texts: &[
        ("0.1", "Sigma 19mm F2.8 [EX] DN"),
        ("0.10", "Zeiss Touit 50mm F2.8 Macro"),
        ("0.11", "Zeiss Loxia 50mm F2"),
        ("0.12", "Zeiss Loxia 35mm F2"),
        ("0.13", "Viltrox 85mm F1.8"),
        ("0.2", "Sigma 30mm F2.8 [EX] DN"),
        ("0.3", "Sigma 60mm F2.8 DN"),
        ("0.4", "Sony E 18-200mm F3.5-6.3 OSS LE"),
        ("0.5", "Tamron 18-200mm F3.5-6.3 Di III VC"),
        ("0.6", "Tokina FiRIN 20mm F2 FE AF"),
        ("0.7", "Tokina FiRIN 20mm F2 FE MF"),
        ("0.8", "Zeiss Touit 12mm F2.8"),
        ("0.9", "Zeiss Touit 32mm F1.8"),
        ("32789.1", "Samyang AF 50mm F1.4"),
        ("32790.1", "Samyang AF 14mm F2.8"),
        ("32794.1", "Samyang AF 24mm F2.8"),
        ("32794.2", "Samyang AF 35mm F2.8"),
        ("32796.1", "Viltrox PFU RBMH 85mm F1.8"),
        ("32823.1", "Samyang AF 85mm F1.4"),
        ("49201.1", "Zeiss Touit 32mm F1.8"),
        ("49201.2", "Zeiss Touit 50mm F2.8"),
        ("49473.1", "Tokina atx-m 85mm F1.8 FE"),
        ("49473.2", "Viltrox 23mm F1.4 E"),
        ("49473.3", "Viltrox 56mm F1.4 E"),
        ("49473.4", "Viltrox 85mm F1.8 II FE"),
        ("49474.1", "Viltrox 13mm F1.4 E"),
        ("49474.10", "Viltrox 20mm F2.8 FE Air"),
        ("49474.11", "Viltrox 135mm F1.8 FE LAB"),
        ("49474.12", "Viltrox 27mm F1.2 E Pro"),
        ("49474.13", "Viltrox 56mm F1.4 E"),
        ("49474.2", "Viltrox 16mm F1.8 FE"),
        ("49474.3", "Viltrox 23mm F1.4 E"),
        ("49474.4", "Viltrox 24mm F1.8 FE"),
        ("49474.5", "Viltrox 28mm F1.8 FE"),
        ("49474.6", "Viltrox 33mm F1.4 E"),
        ("49474.7", "Viltrox 35mm F1.8 FE"),
        ("49474.8", "Viltrox 50mm F1.8 FE"),
        ("49474.9", "Viltrox 75mm F1.2 E Pro"),
        ("51505.1", "Samyang AF 35mm F2.8"),
        ("51510.1", "Samyang AF 35mm F1.8"),
        ("61600.1", "SIRUI 85mm F1.4 FE"),
    ],
    ..Lookup::EMPTY
};

/// AF points for cameras with 15-point AF.
pub static AF_POINT15: Names = &[
    (0, "Upper-left"),
    (1, "Left"),
    (2, "Lower-left"),
    (3, "Far Left"),
    (4, "Top (horizontal)"),
    (5, "Near Right"),
    (6, "Center (horizontal)"),
    (7, "Near Left"),
    (8, "Bottom (horizontal)"),
    (9, "Top (vertical)"),
    (10, "Center (vertical)"),
    (11, "Bottom (vertical)"),
    (12, "Far Right"),
    (13, "Upper-right"),
    (14, "Right"),
    (15, "Lower-right"),
    (16, "Upper-middle"),
    (17, "Lower-middle"),
];

/// AF points for cameras with 19-point AF (verified for A77 firmware 1.07)
pub static AF_POINT19: Names = &[
    (0, "Upper Far Left"),
    (1, "Upper-left (horizontal)"),
    (2, "Far Left (horizontal)"),
    (3, "Left (horizontal)"),
    (4, "Lower Far Left"),
    (5, "Lower-left (horizontal)"),
    (6, "Upper-left (vertical)"),
    (7, "Left (vertical)"),
    (8, "Lower-left (vertical)"),
    (9, "Far Left (vertical)"),
    (10, "Top (horizontal)"),
    (11, "Near Right"),
    (12, "Center (horizontal)"),
    (13, "Near Left"),
    (14, "Bottom (horizontal)"),
    (15, "Top (vertical)"),
    (16, "Upper-middle"),
    (17, "Center (vertical)"),
    (18, "Lower-middle"),
    (19, "Bottom (vertical)"),
    (20, "Upper Far Right"),
    (21, "Upper-right (horizontal)"),
    (22, "Far Right (horizontal)"),
    (23, "Right (horizontal)"),
    (24, "Lower Far Right"),
    (25, "Lower-right (horizontal)"),
    (26, "Far Right (vertical)"),
    (27, "Upper-right (vertical)"),
    (28, "Right (vertical)"),
    (29, "Lower-right (vertical)"),
];

/// ExposureProgram values in Tags 2010 and 94xx.
pub static SONY_EXPOSURE_PROGRAM3: Names = &[
    (0, "Program AE"),
    (1, "Aperture-priority AE"),
    (2, "Shutter speed priority AE"),
    (3, "Manual"),
    (4, "Auto"),
    (5, "iAuto"),
    (6, "Superior Auto"),
    (7, "iAuto+"),
    (8, "Portrait"),
    (9, "Landscape"),
    (10, "Twilight"),
    (11, "Twilight Portrait"),
    (12, "Sunset"),
    (14, "Action (High speed)"),
    (16, "Sports"),
    (17, "Handheld Night Shot"),
    (18, "Anti Motion Blur"),
    (19, "High Sensitivity"),
    (21, "Beach"),
    (22, "Snow"),
    (23, "Fireworks"),
    (26, "Underwater"),
    (27, "Gourmet"),
    (28, "Pet"),
    (29, "Macro"),
    (30, "Backlight Correction HDR"),
    (33, "Sweep Panorama"),
    (36, "Background Defocus"),
    (37, "Soft Skin"),
    (42, "3D Image"),
    (43, "Cont. Priority AE"),
    (45, "Document"),
    (46, "Party"),
];

/// AFInfo 0x940e (SLT models only)
pub static AF_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0x0002)],
    is_sub_dir: &[id(0x0011), id(0x007d)],
    tags: &[
        tag(0x0002, "AFType", &[
            RawConv(|v, cx| cx.keep("AFType", v)),
            PrintMap(&[(1, "15-point"), (2, "19-point"), (3, "79-point")]),
        ]),
        tag(0x0004, "AFStatusActiveSensor", &[
            Condition(|cx| !cx.model().starts_with("ILCA-")),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(0x0005, "FocusMode", &[
            Condition(|cx| cx.model().starts_with("ILCA-")),
            Priority(0),
            PrintMap(&[(0, "Manual"), (2, "AF-S"), (3, "AF-C"), (4, "AF-A"), (6, "DMF")]),
        ]),
        choice(id(0x0007), &[
            info("AFPoint", &[Condition(|cx| cx.get("AFType") == 1), PrintMap(AF_POINT15)]),
            info("AFPoint", &[Condition(|cx| cx.get("AFType") == 2), PrintMap(AF_POINT19)]),
        ]),
        choice(id(0x0008), &[
            info("AFPointInFocus", &[
                Condition(|cx| cx.get("AFType") == 1),
                PrintMap(&[
                    (0, "Upper-left"),
                    (1, "Left"),
                    (2, "Lower-left"),
                    (3, "Far Left"),
                    (4, "Top (horizontal)"),
                    (5, "Near Right"),
                    (6, "Center (horizontal)"),
                    (7, "Near Left"),
                    (8, "Bottom (horizontal)"),
                    (9, "Top (vertical)"),
                    (10, "Center (vertical)"),
                    (11, "Bottom (vertical)"),
                    (12, "Far Right"),
                    (13, "Upper-right"),
                    (14, "Right"),
                    (15, "Lower-right"),
                    (16, "Upper-middle"),
                    (17, "Lower-middle"),
                    (255, "(none)"),
                ]),
            ]),
            info("AFPointInFocus", &[
                Condition(|cx| cx.get("AFType") == 2),
                PrintMap(&[
                    (0, "Upper Far Left"),
                    (1, "Upper-left (horizontal)"),
                    (2, "Far Left (horizontal)"),
                    (3, "Left (horizontal)"),
                    (4, "Lower Far Left"),
                    (5, "Lower-left (horizontal)"),
                    (6, "Upper-left (vertical)"),
                    (7, "Left (vertical)"),
                    (8, "Lower-left (vertical)"),
                    (9, "Far Left (vertical)"),
                    (10, "Top (horizontal)"),
                    (11, "Near Right"),
                    (12, "Center (horizontal)"),
                    (13, "Near Left"),
                    (14, "Bottom (horizontal)"),
                    (15, "Top (vertical)"),
                    (16, "Upper-middle"),
                    (17, "Center (vertical)"),
                    (18, "Lower-middle"),
                    (19, "Bottom (vertical)"),
                    (20, "Upper Far Right"),
                    (21, "Upper-right (horizontal)"),
                    (22, "Far Right (horizontal)"),
                    (23, "Right (horizontal)"),
                    (24, "Lower Far Right"),
                    (25, "Lower-right (horizontal)"),
                    (26, "Far Right (vertical)"),
                    (27, "Upper-right (vertical)"),
                    (28, "Right (vertical)"),
                    (29, "Lower-right (vertical)"),
                    (255, "(none)"),
                ]),
            ]),
        ]),
        choice(id(0x0009), &[
            info("AFPointAtShutterRelease", &[
                Condition(|cx| cx.get("AFType") == 1),
                PrintMap(&[
                    (0, "Upper-left"),
                    (1, "Left"),
                    (2, "Lower-left"),
                    (3, "Far Left"),
                    (4, "Top (horizontal)"),
                    (5, "Near Right"),
                    (6, "Center (horizontal)"),
                    (7, "Near Left"),
                    (8, "Bottom (horizontal)"),
                    (9, "Top (vertical)"),
                    (10, "Center (vertical)"),
                    (11, "Bottom (vertical)"),
                    (12, "Far Right"),
                    (13, "Upper-right"),
                    (14, "Right"),
                    (15, "Lower-right"),
                    (16, "Upper-middle"),
                    (17, "Lower-middle"),
                    (30, "(out of focus)"),
                ]),
            ]),
            info("AFPointAtShutterRelease", &[
                Condition(|cx| cx.get("AFType") == 2),
                PrintMap(&[
                    (0, "Upper Far Left"),
                    (1, "Upper-left (horizontal)"),
                    (2, "Far Left (horizontal)"),
                    (3, "Left (horizontal)"),
                    (4, "Lower Far Left"),
                    (5, "Lower-left (horizontal)"),
                    (6, "Upper-left (vertical)"),
                    (7, "Left (vertical)"),
                    (8, "Lower-left (vertical)"),
                    (9, "Far Left (vertical)"),
                    (10, "Top (horizontal)"),
                    (11, "Near Right"),
                    (12, "Center (horizontal)"),
                    (13, "Near Left"),
                    (14, "Bottom (horizontal)"),
                    (15, "Top (vertical)"),
                    (16, "Upper-middle"),
                    (17, "Center (vertical)"),
                    (18, "Lower-middle"),
                    (19, "Bottom (vertical)"),
                    (20, "Upper Far Right"),
                    (21, "Upper-right (horizontal)"),
                    (22, "Far Right (horizontal)"),
                    (23, "Right (horizontal)"),
                    (24, "Lower Far Right"),
                    (25, "Lower-right (horizontal)"),
                    (26, "Far Right (vertical)"),
                    (27, "Upper-right (vertical)"),
                    (28, "Right (vertical)"),
                    (29, "Lower-right (vertical)"),
                    (30, "(out of focus)"),
                ]),
            ]),
        ]),
        tag(0x000a, "AFAreaMode", &[
            Condition(|cx| !cx.model().starts_with("ILCA-")),
            PrintMap(&[(0, "Wide"), (1, "Spot"), (2, "Local"), (3, "Zone")]),
        ]),
        tag(0x000b, "FocusMode", &[
            Condition(|cx| !cx.model().starts_with("ILCA-")),
            PrintMap(&[(0, "Manual"), (2, "AF-S"), (3, "AF-C"), (4, "AF-A"), (6, "DMF"), (7, "AF-D")]),
        ]),
        tag(0x0010, "AFPointsUsed", &[
            Condition(|cx| cx.model().starts_with("ILCA-")),
            Format("int8u[10]"),
            BitsPerWord(8),
            BitsTotal(80),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[
                    (0, "A5"),
                    (1, "A6"),
                    (2, "A7"),
                    (3, "B2"),
                    (4, "B3"),
                    (5, "B4"),
                    (6, "B5"),
                    (7, "B6"),
                    (8, "B7"),
                    (9, "B8"),
                    (10, "B9"),
                    (11, "B10"),
                    (12, "C1"),
                    (13, "C2"),
                    (14, "C3"),
                    (15, "C4"),
                    (16, "C5"),
                    (17, "C6"),
                    (18, "C7"),
                    (19, "C8"),
                    (20, "C9"),
                    (21, "C10"),
                    (22, "C11"),
                    (23, "D1"),
                    (24, "D2"),
                    (25, "D3"),
                    (26, "D4"),
                    (27, "D5"),
                    (28, "D6"),
                    (29, "D7"),
                    (30, "D8"),
                    (31, "D9"),
                    (32, "D10"),
                    (33, "D11"),
                    (34, "E1"),
                    (35, "E2"),
                    (36, "E3"),
                    (37, "E4"),
                    (38, "E5"),
                    (39, "E6"),
                    (40, "E7"),
                    (41, "E8"),
                    (42, "E9"),
                    (43, "E10"),
                    (44, "E11"),
                    (45, "F1"),
                    (46, "F2"),
                    (47, "F3"),
                    (48, "F4"),
                    (49, "F5"),
                    (50, "F6"),
                    (51, "F7"),
                    (52, "F8"),
                    (53, "F9"),
                    (54, "F10"),
                    (55, "F11"),
                    (56, "G1"),
                    (57, "G2"),
                    (58, "G3"),
                    (59, "G4"),
                    (60, "G5"),
                    (61, "G6"),
                    (62, "G7"),
                    (63, "G8"),
                    (64, "G9"),
                    (65, "G10"),
                    (66, "G11"),
                    (67, "H2"),
                    (68, "H3"),
                    (69, "H4"),
                    (70, "H5"),
                    (71, "H6"),
                    (72, "H7"),
                    (73, "H8"),
                    (74, "H9"),
                    (75, "H10"),
                    (76, "I5"),
                    (77, "I6"),
                    (78, "I7"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        choice(id(0x0011), &[
            info("AFStatus15", &[
                Condition(|cx| cx.get("AFType") == 1),
                Format("int16s[18]"),
                SubTable(&AF_STATUS15),
            ]),
            info("AFStatus19", &[
                Condition(|cx| cx.get("AFType") == 2),
                Format("int16s[30]"),
                SubTable(&AF_STATUS19),
            ]),
        ]),
        tag(0x0037, "AFPoint", &[
            Condition(|cx| cx.get("AFType") == 3),
            PrintMap(&[
                (0, "B4"),
                (1, "C4"),
                (2, "D4"),
                (3, "E4"),
                (4, "F4"),
                (5, "G4"),
                (6, "H4"),
                (7, "B3"),
                (8, "C3"),
                (9, "D3"),
                (10, "E3"),
                (11, "F3"),
                (12, "G3"),
                (13, "H3"),
                (14, "B2"),
                (15, "C2"),
                (16, "D2"),
                (17, "E2"),
                (18, "F2"),
                (19, "G2"),
                (20, "H2"),
                (21, "C1"),
                (22, "D1"),
                (23, "E1"),
                (24, "F1"),
                (25, "G1"),
                (26, "A7 Vertical"),
                (27, "A6 Vertical"),
                (28, "A5 Vertical"),
                (29, "C7 Vertical"),
                (30, "C6 Vertical"),
                (31, "C5 Vertical"),
                (32, "E7 Vertical"),
                (33, "E6 Center Vertical"),
                (34, "E5 Vertical"),
                (35, "G7 Vertical"),
                (36, "G6 Vertical"),
                (37, "G5 Vertical"),
                (38, "I7 Vertical"),
                (39, "I6 Vertical"),
                (40, "I5 Vertical"),
                (41, "A7"),
                (42, "B7"),
                (43, "C7"),
                (44, "D7"),
                (45, "E7"),
                (46, "F7"),
                (47, "G7"),
                (48, "H7"),
                (49, "I7"),
                (50, "A6"),
                (51, "B6"),
                (52, "C6"),
                (53, "D6"),
                (54, "E6 Center"),
                (55, "F6"),
                (56, "G6"),
                (57, "H6"),
                (58, "I6"),
                (59, "A5"),
                (60, "B5"),
                (61, "C5"),
                (62, "D5"),
                (63, "E5"),
                (64, "F5"),
                (65, "G5"),
                (66, "H5"),
                (67, "I5"),
                (68, "C11"),
                (69, "D11"),
                (70, "E11"),
                (71, "F11"),
                (72, "G11"),
                (73, "B10"),
                (74, "C10"),
                (75, "D10"),
                (76, "E10"),
                (77, "F10"),
                (78, "G10"),
                (79, "H10"),
                (80, "B9"),
                (81, "C9"),
                (82, "D9"),
                (83, "E9"),
                (84, "F9"),
                (85, "G9"),
                (86, "H9"),
                (87, "B8"),
                (88, "C8"),
                (89, "D8"),
                (90, "E8"),
                (91, "F8"),
                (92, "G8"),
                (93, "H8"),
                (94, "E6 Center F2.8"),
                (255, "(none)"),
            ]),
        ]),
        tag(0x0038, "AFPointInFocus", &[
            Condition(|cx| cx.get("AFType") == 3),
            PrintMap(&[
                (0, "B4"),
                (1, "C4"),
                (2, "D4"),
                (3, "E4"),
                (4, "F4"),
                (5, "G4"),
                (6, "H4"),
                (7, "B3"),
                (8, "C3"),
                (9, "D3"),
                (10, "E3"),
                (11, "F3"),
                (12, "G3"),
                (13, "H3"),
                (14, "B2"),
                (15, "C2"),
                (16, "D2"),
                (17, "E2"),
                (18, "F2"),
                (19, "G2"),
                (20, "H2"),
                (21, "C1"),
                (22, "D1"),
                (23, "E1"),
                (24, "F1"),
                (25, "G1"),
                (26, "A7 Vertical"),
                (27, "A6 Vertical"),
                (28, "A5 Vertical"),
                (29, "C7 Vertical"),
                (30, "C6 Vertical"),
                (31, "C5 Vertical"),
                (32, "E7 Vertical"),
                (33, "E6 Center Vertical"),
                (34, "E5 Vertical"),
                (35, "G7 Vertical"),
                (36, "G6 Vertical"),
                (37, "G5 Vertical"),
                (38, "I7 Vertical"),
                (39, "I6 Vertical"),
                (40, "I5 Vertical"),
                (41, "A7"),
                (42, "B7"),
                (43, "C7"),
                (44, "D7"),
                (45, "E7"),
                (46, "F7"),
                (47, "G7"),
                (48, "H7"),
                (49, "I7"),
                (50, "A6"),
                (51, "B6"),
                (52, "C6"),
                (53, "D6"),
                (54, "E6 Center"),
                (55, "F6"),
                (56, "G6"),
                (57, "H6"),
                (58, "I6"),
                (59, "A5"),
                (60, "B5"),
                (61, "C5"),
                (62, "D5"),
                (63, "E5"),
                (64, "F5"),
                (65, "G5"),
                (66, "H5"),
                (67, "I5"),
                (68, "C11"),
                (69, "D11"),
                (70, "E11"),
                (71, "F11"),
                (72, "G11"),
                (73, "B10"),
                (74, "C10"),
                (75, "D10"),
                (76, "E10"),
                (77, "F10"),
                (78, "G10"),
                (79, "H10"),
                (80, "B9"),
                (81, "C9"),
                (82, "D9"),
                (83, "E9"),
                (84, "F9"),
                (85, "G9"),
                (86, "H9"),
                (87, "B8"),
                (88, "C8"),
                (89, "D8"),
                (90, "E8"),
                (91, "F8"),
                (92, "G8"),
                (93, "H8"),
                (94, "E6 Center F2.8"),
                (255, "(none)"),
            ]),
        ]),
        tag(0x0039, "AFPointAtShutterRelease", &[
            Condition(|cx| cx.get("AFType") == 3),
            PrintMap(&[
                (0, "B4"),
                (1, "C4"),
                (2, "D4"),
                (3, "E4"),
                (4, "F4"),
                (5, "G4"),
                (6, "H4"),
                (7, "B3"),
                (8, "C3"),
                (9, "D3"),
                (10, "E3"),
                (11, "F3"),
                (12, "G3"),
                (13, "H3"),
                (14, "B2"),
                (15, "C2"),
                (16, "D2"),
                (17, "E2"),
                (18, "F2"),
                (19, "G2"),
                (20, "H2"),
                (21, "C1"),
                (22, "D1"),
                (23, "E1"),
                (24, "F1"),
                (25, "G1"),
                (26, "A7 Vertical"),
                (27, "A6 Vertical"),
                (28, "A5 Vertical"),
                (29, "C7 Vertical"),
                (30, "C6 Vertical"),
                (31, "C5 Vertical"),
                (32, "E7 Vertical"),
                (33, "E6 Center Vertical"),
                (34, "E5 Vertical"),
                (35, "G7 Vertical"),
                (36, "G6 Vertical"),
                (37, "G5 Vertical"),
                (38, "I7 Vertical"),
                (39, "I6 Vertical"),
                (40, "I5 Vertical"),
                (41, "A7"),
                (42, "B7"),
                (43, "C7"),
                (44, "D7"),
                (45, "E7"),
                (46, "F7"),
                (47, "G7"),
                (48, "H7"),
                (49, "I7"),
                (50, "A6"),
                (51, "B6"),
                (52, "C6"),
                (53, "D6"),
                (54, "E6 Center"),
                (55, "F6"),
                (56, "G6"),
                (57, "H6"),
                (58, "I6"),
                (59, "A5"),
                (60, "B5"),
                (61, "C5"),
                (62, "D5"),
                (63, "E5"),
                (64, "F5"),
                (65, "G5"),
                (66, "H5"),
                (67, "I5"),
                (68, "C11"),
                (69, "D11"),
                (70, "E11"),
                (71, "F11"),
                (72, "G11"),
                (73, "B10"),
                (74, "C10"),
                (75, "D10"),
                (76, "E10"),
                (77, "F10"),
                (78, "G10"),
                (79, "H10"),
                (80, "B9"),
                (81, "C9"),
                (82, "D9"),
                (83, "E9"),
                (84, "F9"),
                (85, "G9"),
                (86, "H9"),
                (87, "B8"),
                (88, "C8"),
                (89, "D8"),
                (90, "E8"),
                (91, "F8"),
                (92, "G8"),
                (93, "H8"),
                (94, "E6 Center F2.8"),
                (95, "(none)"),
            ]),
        ]),
        tag(0x003a, "AFAreaMode", &[
            Condition(|cx| cx.model().starts_with("ILCA-")),
            PrintMap(&[(0, "Wide"), (1, "Center"), (2, "Flexible Spot"), (3, "Zone"), (4, "Expanded Flexible Spot")]),
        ]),
        tag(0x003b, "AFStatusActiveSensor", &[
            Condition(|cx| cx.model().starts_with("ILCA-")),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(0x0043, "ExposureProgram", &[
            Condition(|cx| cx.model().starts_with("ILCA-")),
            Priority(0),
            PrintMap(SONY_EXPOSURE_PROGRAM3),
        ]),
        tag(0x0050, "AFMicroAdj", &[Condition(|cx| cx.model().starts_with("ILCA-")), Format("int8s")]),
        tag(0x007d, "AFStatus79", &[
            Condition(|cx| cx.get("AFType") == 3),
            Format("int16s[95]"),
            SubTable(&AF_STATUS79),
        ]),
        tag(0x016e, "AFPointsUsed", &[
            Condition(|cx| !cx.model().starts_with("ILCA-")),
            Format("int32u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[
                    (0, "Center"),
                    (1, "Top"),
                    (2, "Upper-right"),
                    (3, "Right"),
                    (4, "Lower-right"),
                    (5, "Bottom"),
                    (6, "Lower-left"),
                    (7, "Left"),
                    (8, "Upper-left"),
                    (9, "Far Right"),
                    (10, "Far Left"),
                    (11, "Upper-middle"),
                    (12, "Near Right"),
                    (13, "Lower-middle"),
                    (14, "Near Left"),
                    (15, "Upper Far Right"),
                    (16, "Lower Far Right"),
                    (17, "Lower Far Left"),
                    (18, "Upper Far Left"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x017d, "AFMicroAdj", &[Condition(|cx| !cx.model().starts_with("ILCA-")), Format("int8s")]),
        tag(0x017e, "ExposureProgram", &[
            Condition(|cx| !cx.model().starts_with("ILCA-")),
            Priority(0),
            PrintMap(SONY_EXPOSURE_PROGRAM3),
        ]),
    ],
    ..TableDef::new("Sony::AFInfo")
};

/// AF Point Status.
pub static AF_STATUS15: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "AFStatusUpper-left", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(2, "AFStatusLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(4, "AFStatusLower-left", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(6, "AFStatusFarLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(8, "AFStatusTopHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(10, "AFStatusNearRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(12, "AFStatusCenterHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(14, "AFStatusNearLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(16, "AFStatusBottomHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(18, "AFStatusTopVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(20, "AFStatusCenterVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(22, "AFStatusBottomVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(24, "AFStatusFarRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(26, "AFStatusUpper-right", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(28, "AFStatusRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(30, "AFStatusLower-right", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(32, "AFStatusUpper-middle", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(34, "AFStatusLower-middle", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
    ],
    ..TableDef::binary_rw("Sony::AFStatus15")
};

/// AF Point Status.
pub static AF_STATUS19: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "AFStatusUpperFarLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(2, "AFStatusUpper-leftHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(4, "AFStatusFarLeftHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(6, "AFStatusLeftHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(8, "AFStatusLowerFarLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(10, "AFStatusLower-leftHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(12, "AFStatusUpper-leftVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(14, "AFStatusLeftVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(16, "AFStatusLower-leftVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(18, "AFStatusFarLeftVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(20, "AFStatusTopHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(22, "AFStatusNearRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(24, "AFStatusCenterHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(26, "AFStatusNearLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(28, "AFStatusBottomHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(30, "AFStatusTopVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(32, "AFStatusUpper-middle", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(34, "AFStatusCenterVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(36, "AFStatusLower-middle", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(38, "AFStatusBottomVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(40, "AFStatusUpperFarRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(42, "AFStatusUpper-rightHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(44, "AFStatusFarRightHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(46, "AFStatusRightHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(48, "AFStatusLowerFarRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(50, "AFStatusLower-rightHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(52, "AFStatusFarRightVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(54, "AFStatusUpper-rightVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(56, "AFStatusRightVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(58, "AFStatusLower-rightVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
    ],
    ..TableDef::binary_rw("Sony::AFStatus19")
};

/// AF Point Status.
pub static AF_STATUS79: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "AFStatus_00_B4", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(2, "AFStatus_01_C4", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(4, "AFStatus_02_D4", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(6, "AFStatus_03_E4", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(8, "AFStatus_04_F4", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(10, "AFStatus_05_G4", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(12, "AFStatus_06_H4", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(14, "AFStatus_07_B3", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(16, "AFStatus_08_C3", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(18, "AFStatus_09_D3", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(20, "AFStatus_10_E3", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(22, "AFStatus_11_F3", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(24, "AFStatus_12_G3", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(26, "AFStatus_13_H3", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(28, "AFStatus_14_B2", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(30, "AFStatus_15_C2", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(32, "AFStatus_16_D2", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(34, "AFStatus_17_E2", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(36, "AFStatus_18_F2", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(38, "AFStatus_19_G2", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(40, "AFStatus_20_H2", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(42, "AFStatus_21_C1", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(44, "AFStatus_22_D1", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(46, "AFStatus_23_E1", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(48, "AFStatus_24_F1", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(50, "AFStatus_25_G1", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(52, "AFStatus_26_A7_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(54, "AFStatus_27_A6_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(56, "AFStatus_28_A5_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(58, "AFStatus_29_C7_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(60, "AFStatus_30_C6_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(62, "AFStatus_31_C5_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(64, "AFStatus_32_E7_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(66, "AFStatus_33_E6_Center_Vertical", &[
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(68, "AFStatus_34_E5_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(70, "AFStatus_35_G7_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(72, "AFStatus_36_G6_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(74, "AFStatus_37_G5_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(76, "AFStatus_38_I7_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(78, "AFStatus_39_I6_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(80, "AFStatus_40_I5_Vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(82, "AFStatus_41_A7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(84, "AFStatus_42_B7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(86, "AFStatus_43_C7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(88, "AFStatus_44_D7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(90, "AFStatus_45_E7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(92, "AFStatus_46_F7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(94, "AFStatus_47_G7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(96, "AFStatus_48_H7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(98, "AFStatus_49_I7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(100, "AFStatus_50_A6", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(102, "AFStatus_51_B6", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(104, "AFStatus_52_C6", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(106, "AFStatus_53_D6", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(108, "AFStatus_54_E6_Center", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(110, "AFStatus_55_F6", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(112, "AFStatus_56_G6", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(114, "AFStatus_57_H6", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(116, "AFStatus_58_I6", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(118, "AFStatus_59_A5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(120, "AFStatus_60_B5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(122, "AFStatus_61_C5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(124, "AFStatus_62_D5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(126, "AFStatus_63_E5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(128, "AFStatus_64_F5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(130, "AFStatus_65_G5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(132, "AFStatus_66_H5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(134, "AFStatus_67_I5", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(136, "AFStatus_68_C11", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(138, "AFStatus_69_D11", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(140, "AFStatus_70_E11", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(142, "AFStatus_71_F11", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(144, "AFStatus_72_G11", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(146, "AFStatus_73_B10", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(148, "AFStatus_74_C10", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(150, "AFStatus_75_D10", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(152, "AFStatus_76_E10", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(154, "AFStatus_77_F10", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(156, "AFStatus_78_G10", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(158, "AFStatus_79_H10", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(160, "AFStatus_80_B9", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(162, "AFStatus_81_C9", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(164, "AFStatus_82_D9", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(166, "AFStatus_83_E9", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(168, "AFStatus_84_F9", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(170, "AFStatus_85_G9", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(172, "AFStatus_86_H9", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(174, "AFStatus_87_B8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(176, "AFStatus_88_C8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(178, "AFStatus_89_D8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(180, "AFStatus_90_E8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(182, "AFStatus_91_F8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(184, "AFStatus_92_G8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(186, "AFStatus_93_H8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(188, "AFStatus_94_E6_Center_F2-8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
    ],
    ..TableDef::binary_rw("Sony::AFStatus79")
};

/// Camera information for the A700/A850/A900.
pub static CAMERA_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensSpec", &[
            Format("undef[8]"),
            ValueConv(|v, _| conv_lens_spec(&swap_bytes(v))),
            ValueConvInv(|v, _| swap_bytes(&conv_inv_lens_spec(v))),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, false)),
        ]),
        tag(20, "FocusModeSetting", &[PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A"), (4, "DMF")])]),
        tag(21, "AFPointSelected", &[PrintMap(&[
            (0, "Auto"),
            (1, "Center"),
            (2, "Top"),
            (3, "Upper-right"),
            (4, "Right"),
            (5, "Lower-right"),
            (6, "Bottom"),
            (7, "Lower-left"),
            (8, "Left"),
            (9, "Upper-left"),
            (10, "Far Right"),
            (11, "Far Left"),
        ])]),
        tag(25, "AFPoint", &[PrintMap(&[
            (0, "Upper-left"),
            (1, "Left"),
            (2, "Lower-left"),
            (3, "Far Left"),
            (4, "Bottom Assist-left"),
            (5, "Bottom"),
            (6, "Bottom Assist-right"),
            (7, "Center (7)"),
            (8, "Center (horizontal)"),
            (9, "Center (9)"),
            (10, "Center (10)"),
            (11, "Center (11)"),
            (12, "Center (12)"),
            (13, "Center (vertical)"),
            (14, "Center (14)"),
            (15, "Top Assist-left"),
            (16, "Top"),
            (17, "Top Assist-right"),
            (18, "Far Right"),
            (19, "Upper-right"),
            (20, "Right"),
            (21, "Lower-right"),
            (22, "Center F2.8"),
        ])]),
        tag(30, "AFStatusActiveSensor", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(32, "AFStatusUpper-left", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(34, "AFStatusLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(36, "AFStatusLower-left", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(38, "AFStatusFarLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(40, "AFStatusBottomAssist-left", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(42, "AFStatusBottom", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(44, "AFStatusBottomAssist-right", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(46, "AFStatusCenter-7", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(48, "AFStatusCenter-horizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(50, "AFStatusCenter-9", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(52, "AFStatusCenter-10", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(54, "AFStatusCenter-11", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(56, "AFStatusCenter-12", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(58, "AFStatusCenter-vertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(60, "AFStatusCenter-14", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(62, "AFStatusTopAssist-left", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(64, "AFStatusTop", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(66, "AFStatusTopAssist-right", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(68, "AFStatusFarRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(70, "AFStatusUpper-right", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(72, "AFStatusRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(74, "AFStatusLower-right", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(76, "AFStatusCenterF2-8", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(304, "AFMicroAdjValue", &[
            Condition(|cx| re!(r"^DSLR-A(850|900)\b").is_match(cx.model())),
            ValueConv(|v, _| v - 20),
            ValueConvInv(|v, _| v + 20),
        ]),
        tag(305, "AFMicroAdjMode", &[
            Condition(|cx| re!(r"^DSLR-A(850|900)\b").is_match(cx.model())),
            Mask(0x80),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        key("305.1", "AFMicroAdjRegisteredLenses", &[
            Condition(|cx| re!(r"^DSLR-A(850|900)\b").is_match(cx.model())),
            Mask(0x7f),
        ]),
    ],
    ..TableDef::binary_rw("Sony::CameraInfo")
};

/// Camera information for other DSLR models.
pub static CAMERA_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensSpec", &[
            Format("undef[8]"),
            ValueConv(|v, _| conv_lens_spec(v)),
            ValueConvInv(|v, _| conv_inv_lens_spec(v)),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, false)),
        ]),
        tag(20, "AFPointSelected", &[PrintMap(&[
            (0, "Auto"),
            (1, "Center"),
            (2, "Top"),
            (3, "Upper-right"),
            (4, "Right"),
            (5, "Lower-right"),
            (6, "Bottom"),
            (7, "Lower-left"),
            (8, "Left"),
            (9, "Upper-left"),
        ])]),
        tag(21, "FocusModeSetting", &[PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A"), (4, "DMF")])]),
        tag(24, "AFPoint", &[PrintMap(&[
            (0, "Top-right"),
            (1, "Bottom-right"),
            (2, "Bottom"),
            (3, "Middle Horizontal"),
            (4, "Center Vertical"),
            (5, "Top"),
            (6, "Top-left"),
            (7, "Bottom-left"),
        ])]),
        tag(27, "AFStatusActiveSensor", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(29, "AFStatusTop-right", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(31, "AFStatusBottom-right", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(33, "AFStatusBottom", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(35, "AFStatusMiddleHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(37, "AFStatusCenterVertical", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(39, "AFStatusTop", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(41, "AFStatusTop-left", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(43, "AFStatusBottom-left", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(45, "AFStatusLeft", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(47, "AFStatusCenterHorizontal", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
        tag(49, "AFStatusRight", &[Format("int16s"), PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR)]),
    ],
    ..TableDef::binary_rw("Sony::CameraInfo2")
};

/// Camera information for the A55 (also valid for A33, A35, A560, A580.
pub static CAMERA_INFO3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(35)],
    tags: &[
        tag(0, "LensSpec", &[
            Condition(|cx| !cx.model().starts_with("NEX-5C")),
            Format("undef[8]"),
            ValueConv(|v, _| conv_lens_spec(v)),
            ValueConvInv(|v, _| conv_inv_lens_spec(v)),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, false)),
        ]),
        tag(14, "FocalLength", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Priority(0),
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" mm").replace(v, "")),
        ]),
        tag(16, "FocalLengthTeleZoom", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Format("int16u"),
            ValueConv(|v, _| v * 2 / 3),
            ValueConvInv(|v, _| int(v * 3 / 2 + 0.5)),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" mm").replace(v, "")),
        ]),
        tag(20, "AFPointSelected", &[
            Condition(|cx| re!(r"^(DSLR-A(450|500|550))\b").is_match(cx.model())),
            PrintMap(&[
                (0, "Auto"),
                (1, "Center"),
                (2, "Top"),
                (3, "Upper-right"),
                (4, "Right"),
                (5, "Lower-right"),
                (6, "Bottom"),
                (7, "Lower-left"),
                (8, "Left"),
                (9, "Upper-left"),
            ]),
        ]),
        tag(21, "FocusMode", &[
            Condition(|cx| re!(r"^(DSLR-A(450|500|550))\b").is_match(cx.model())),
            PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A")]),
        ]),
        tag(24, "AFPoint", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            PrintMap(&[
                (0, "Top-right"),
                (1, "Bottom-right"),
                (2, "Bottom"),
                (3, "Middle Horizontal"),
                (4, "Center Vertical"),
                (5, "Top"),
                (6, "Top-left"),
                (7, "Bottom-left"),
            ]),
        ]),
        tag(25, "FocusStatus", &[
            Condition(|cx| re!(r"^(SLT-|DSLR-A(560|580))\b").is_match(cx.model())),
            PrintMap(&[
                (0, "Manual - Not confirmed (0)"),
                (4, "Manual - Not confirmed (4)"),
                (16, "AF-C - Confirmed"),
                (24, "AF-C - Not Confirmed"),
                (64, "AF-S - Confirmed"),
            ]),
        ]),
        tag(27, "AFStatusActiveSensor", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(28, "AFPointSelected", &[
            Condition(|cx| re!(r"^(SLT-|DSLR-A(560|580))\b").is_match(cx.model())),
            PrintMap(&[
                (0, "Auto"),
                (1, "Center"),
                (2, "Top"),
                (3, "Upper-right"),
                (4, "Right"),
                (5, "Lower-right"),
                (6, "Bottom"),
                (7, "Lower-left"),
                (8, "Left"),
                (9, "Upper-left"),
                (10, "Far Right"),
                (11, "Far Left"),
                (12, "Upper-middle"),
                (13, "Near Right"),
                (14, "Lower-middle"),
                (15, "Near Left"),
            ]),
        ]),
        choice(id(29), &[
            info("FocusMode", &[
                Condition(|cx| re!(r"^(SLT-|DSLR-A(560|580))\b").is_match(cx.model())),
                PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A")]),
            ]),
            info("AFStatusTop-right", &[
                Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
                Format("int16s"),
                PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
            ]),
        ]),
        tag(31, "AFStatusBottom-right", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(32, "AFPoint", &[
            Condition(|cx| re!(r"^(SLT-|DSLR-A(560|580))\b").is_match(cx.model())),
            PrintMap(&[
                (0, "Upper-left"),
                (1, "Left"),
                (2, "Lower-left"),
                (3, "Far Left"),
                (4, "Top (horizontal)"),
                (5, "Near Right"),
                (6, "Center (horizontal)"),
                (7, "Near Left"),
                (8, "Bottom (horizontal)"),
                (9, "Top (vertical)"),
                (10, "Center (vertical)"),
                (11, "Bottom (vertical)"),
                (12, "Far Right"),
                (13, "Upper-right"),
                (14, "Right"),
                (15, "Lower-right"),
                (16, "Upper-middle"),
                (17, "Lower-middle"),
                (255, "(none)"),
            ]),
        ]),
        choice(id(33), &[
            info("AFStatusActiveSensor", &[
                Condition(|cx| re!(r"^(SLT-|DSLR-A(560|580))\b").is_match(cx.model())),
                Format("int16s"),
                PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
            ]),
            info("AFStatusBottom", &[
                Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
                Format("int16s"),
                PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
            ]),
        ]),
        choice(id(35), &[
            info("AFStatus15", &[
                Condition(|cx| re!(r"^(SLT-|DSLR-A(560|580))\b").is_match(cx.model())),
                Format("int16s[18]"),
                SubTable(&AF_STATUS15),
            ]),
            info("AFStatusMiddleHorizontal", &[
                Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
                Format("int16s"),
                PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
            ]),
        ]),
        tag(37, "AFStatusCenterVertical", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(39, "AFStatusTop", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(41, "AFStatusTop-left", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(43, "AFStatusBottom-left", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(45, "AFStatusLeft", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(47, "AFStatusCenterHorizontal", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
        tag(49, "AFStatusRight", &[
            Condition(|cx| re!(r"^DSLR-A(450|500|550)\b").is_match(cx.model())),
            Format("int16s"),
            PrintLookup(&minolta::AF_STATUS_ACTIVE_SENSOR),
        ]),
    ],
    ..TableDef::binary_rw("Sony::CameraInfo3")
};

/// Camera information for other models.
pub static CAMERA_INFO_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary_rw("Sony::CameraInfoUnknown")
};

/// ExposureProgram values.
pub static SONY_EXPOSURE_PROGRAM: Names = &[
    (0, "Auto"),
    (1, "Manual"),
    (2, "Program AE"),
    (3, "Aperture-priority AE"),
    (4, "Shutter speed priority AE"),
    (8, "Program Shift A"),
    (9, "Program Shift S"),
    (16, "Portrait"),
    (17, "Sports"),
    (18, "Sunset"),
    (19, "Night Portrait"),
    (20, "Landscape"),
    (21, "Macro"),
    (35, "Auto No Flash"),
];

/// Camera settings (decoded mainly from A200)
pub static CAMERA_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "ExposureTime", &[
            ValueConv(|v, _| if v.truthy() { pow(2, 6 - v / 8) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((6 - ln(v) / LN_2) * 8 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(1, "FNumber", &[
            ValueConv(|v, _| pow(2, (v / 8 - 1) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| print_f_number(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(2, "HighSpeedSync", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(3, "ExposureCompensationSet", &[
            ValueConv(|v, _| (v - 128) / 24),
            ValueConvInv(|v, _| int(v * 24 + 128.5)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(4, "DriveMode", &[
            Mask(0xff),
            PrintHex,
            PrintMap(&[
                (1, "Single Frame"),
                (2, "Continuous High"),
                (4, "Self-timer 10 sec"),
                (5, "Self-timer 2 sec, Mirror Lock-up"),
                (6, "Single-frame Bracketing"),
                (7, "Continuous Bracketing"),
                (0xa, "Remote Commander"),
                (0xb, "Mirror Lock-up"),
                (0x12, "Continuous Low"),
                (0x18, "White Balance Bracketing Low"),
                (0x19, "D-Range Optimizer Bracketing Low"),
                (0x28, "White Balance Bracketing High"),
                (0x29, "D-Range Optimizer Bracketing High"),
            ]),
        ]),
        tag(5, "WhiteBalanceSetting", &[PrintMap(&[
            (2, "Auto"),
            (4, "Daylight"),
            (5, "Fluorescent"),
            (6, "Tungsten"),
            (7, "Flash"),
            (16, "Cloudy"),
            (17, "Shade"),
            (18, "Color Temperature/Color Filter"),
            (32, "Custom 1"),
            (33, "Custom 2"),
            (34, "Custom 3"),
        ])]),
        tag(6, "WhiteBalanceFineTune", &[
            ValueConv(|v, _| if v > 128 { v - 256 } else { v.clone() }),
            ValueConvInv(|v, _| if v < 0 { v + 256 } else { v.clone() }),
        ]),
        tag(7, "ColorTemperatureSet", &[
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " K"]),
            PrintConvInv(|v, _| re!("(?i) ?K$").replace(v, "")),
        ]),
        tag(8, "ColorCompensationFilterSet", &[
            ValueConv(|v, _| if v > 128 { v - 256 } else { v.clone() }),
            ValueConvInv(|v, _| if v < 0 { v + 256 } else { v.clone() }),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(12, "ColorTemperatureCustom", &[
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " K"]),
            PrintConvInv(|v, _| re!("(?i) ?K$").replace(v, "")),
        ]),
        tag(13, "ColorCompensationFilterCustom", &[
            ValueConv(|v, _| if v > 128 { v - 256 } else { v.clone() }),
            ValueConvInv(|v, _| if v < 0 { v + 256 } else { v.clone() }),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(15, "WhiteBalance", &[PrintMap(&[
            (2, "Auto"),
            (4, "Daylight"),
            (5, "Fluorescent"),
            (6, "Tungsten"),
            (7, "Flash"),
            (12, "Color Temperature"),
            (13, "Color Filter"),
            (14, "Custom"),
            (16, "Cloudy"),
            (17, "Shade"),
        ])]),
        tag(16, "FocusModeSetting", &[PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A"), (4, "DMF")])]),
        tag(17, "AFAreaMode", &[PrintMap(&[(0, "Wide"), (1, "Local"), (2, "Spot")])]),
        tag(18, "AFPointSetting", &[
            Format("int16u"),
            PrintMap(&[
                (1, "Center"),
                (2, "Top"),
                (3, "Upper-right"),
                (4, "Right"),
                (5, "Lower-right"),
                (6, "Bottom"),
                (7, "Lower-left"),
                (8, "Left"),
                (9, "Upper-left"),
                (10, "Far Right"),
                (11, "Far Left"),
            ]),
        ]),
        tag(19, "FlashMode", &[PrintMap(&[
            (0, "Autoflash"),
            (2, "Rear Sync"),
            (3, "Wireless"),
            (4, "Fill-flash"),
            (5, "Flash Off"),
            (6, "Slow Sync"),
        ])]),
        tag(20, "FlashExposureCompSet", &[
            Description("Flash Exposure Comp. Setting"),
            ValueConv(|v, _| (v - 128) / 24),
            ValueConvInv(|v, _| int(v * 24 + 128.5)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(21, "MeteringMode", &[PrintMap(&[(1, "Multi-segment"), (2, "Center-weighted average"), (4, "Spot")])]),
        tag(22, "ISOSetting", &[
            ValueConv(|v, _| if v.truthy() { exp((v / 8 - 6) * LN_2) * 100 } else { v.clone() }),
            ValueConvInv(|v, _| if v.truthy() { 8 * (ln(v / 100) / LN_2 + 6) } else { v.clone() }),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.0f", v) } else { "Auto".into() }),
            PrintConvInv(|v, _| if re!("(?i)auto").is_match(v) { 0.into() } else { v.clone() }),
        ]),
        tag(24, "DynamicRangeOptimizerMode", &[PrintMap(&[
            (0, "Off"),
            (1, "Standard"),
            (2, "Advanced Auto"),
            (3, "Advanced Level"),
        ])]),
        tag(25, "DynamicRangeOptimizerLevel", &[]),
        tag(26, "CreativeStyle", &[PrintMap(&[
            (1, "Standard"),
            (2, "Vivid"),
            (3, "Portrait"),
            (4, "Landscape"),
            (5, "Sunset"),
            (6, "Night View/Portrait"),
            (8, "B&W"),
            (9, "Adobe RGB"),
            (11, "Neutral"),
            (12, "Clear"),
            (13, "Deep"),
            (14, "Light"),
            (15, "Autumn Leaves"),
            (16, "Sepia"),
        ])]),
        tag(27, "ColorSpace", &[PrintMap(&[(0, "sRGB"), (1, "Adobe RGB"), (5, "Adobe RGB (A700)")])]),
        tag(28, "Sharpness", &[
            ValueConv(|v, _| v - 10),
            ValueConvInv(|v, _| v + 10),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(29, "Contrast", &[
            ValueConv(|v, _| v - 10),
            ValueConvInv(|v, _| v + 10),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(30, "Saturation", &[
            ValueConv(|v, _| v - 10),
            ValueConvInv(|v, _| v + 10),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(31, "ZoneMatchingValue", &[
            ValueConv(|v, _| v - 10),
            ValueConvInv(|v, _| v + 10),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(34, "Brightness", &[
            ValueConv(|v, _| v - 10),
            ValueConvInv(|v, _| v + 10),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(35, "FlashControl", &[PrintMap(&[(0, "ADI"), (1, "Pre-flash TTL"), (2, "Manual")])]),
        tag(40, "PrioritySetupShutterRelease", &[PrintMap(&[(0, "AF"), (1, "Release")])]),
        tag(41, "AFIlluminator", &[PrintMap(&[(0, "Auto"), (1, "Off")])]),
        tag(42, "AFWithShutter", &[PrintMap(&[(0, "On"), (1, "Off")])]),
        tag(43, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(44, "HighISONoiseReduction", &[PrintMap(&[(0, "Normal"), (1, "Low"), (2, "High"), (3, "Off")])]),
        tag(45, "ImageStyle", &[PrintMap(&[
            (1, "Standard"),
            (2, "Vivid"),
            (3, "Portrait"),
            (4, "Landscape"),
            (5, "Sunset"),
            (7, "Night View/Portrait"),
            (8, "B&W"),
            (9, "Adobe RGB"),
            (11, "Neutral"),
            (129, "StyleBox1"),
            (130, "StyleBox2"),
            (131, "StyleBox3"),
            (132, "StyleBox4"),
            (133, "StyleBox5"),
            (134, "StyleBox6"),
        ])]),
        tag(46, "FocusModeSwitch", &[PrintMap(&[(0, "AF"), (1, "Manual")])]),
        tag(47, "ShutterSpeedSetting", &[
            ValueConv(|v, _| if v.truthy() { pow(2, 6 - v / 8) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((6 - ln(v) / LN_2) * 8 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(48, "ApertureSetting", &[
            ValueConv(|v, _| pow(2, (v / 8 - 1) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| print_f_number(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(60, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM)]),
        tag(61, "ImageStabilizationSetting", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(62, "FlashAction", &[PrintMap(&[
            (0, "Did not fire"),
            (1, "Fired"),
            (2, "External Flash, Did not fire"),
            (3, "External Flash, Fired"),
        ])]),
        tag(63, "Rotation", &[PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 90 CW"), (2, "Rotate 270 CW")])]),
        tag(64, "AELock", &[PrintMap(&[(1, "Off"), (2, "On")])]),
        tag(76, "FlashAction2", &[PrintMap(&[
            (1, "Fired, Autoflash"),
            (2, "Fired, Fill-flash"),
            (3, "Fired, Rear Sync"),
            (4, "Fired, Wireless"),
            (5, "Did not fire"),
            (6, "Fired, Slow Sync"),
            (17, "Fired, Autoflash, Red-eye reduction"),
            (18, "Fired, Fill-flash, Red-eye reduction"),
            (34, "Fired, Fill-flash, HSS"),
        ])]),
        tag(77, "FocusMode", &[PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A"), (4, "DMF")])]),
        tag(80, "BatteryState", &[PrintMap(&[
            (2, "Empty"),
            (3, "Very Low"),
            (4, "Low"),
            (5, "Sufficient"),
            (6, "Full"),
        ])]),
        tag(81, "BatteryLevel", &[PrintConv(|v, _| cat![v, "%"]), PrintConvInv(|v, _| re!(r"\s*%").replace(v, ""))]),
        tag(83, "FocusStatus", &[PrintLookup(&Lookup {
            numbers: &[(0, "Not confirmed"), (4, "Not confirmed, Tracking")],
            bits: Some(&[(0, "Confirmed"), (1, "Failed"), (2, "Tracking")]),
            ..Lookup::EMPTY
        })]),
        tag(84, "SonyImageSize", &[PrintMap(&[(1, "Large"), (2, "Medium"), (3, "Small")])]),
        tag(85, "AspectRatio", &[PrintMap(&[(1, "3:2"), (2, "16:9")])]),
        tag(86, "Quality", &[PrintMap(&[
            (0, "RAW"),
            (2, "CRAW"),
            (16, "Extra Fine"),
            (32, "Fine"),
            (34, "RAW + JPEG"),
            (35, "CRAW + JPEG"),
            (48, "Standard"),
        ])]),
        tag(88, "ExposureLevelIncrements", &[PrintMap(&[(33, "1/3 EV"), (50, "1/2 EV")])]),
        tag(106, "RedEyeReduction", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(154, "FolderNumber", &[
            Mask(0x3ff),
            PrintConv(|v, _| sprintf!("%.3d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(155, "ImageNumber", &[
            Mask(0x3fff),
            PrintConv(|v, _| sprintf!("%.4d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::binary_rw("Sony::CameraSettings")
};

/// Camera settings (A230, A290, A330, A380 and A390)
pub static CAMERA_SETTINGS2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "ExposureTime", &[
            ValueConv(|v, _| if v.truthy() { pow(2, 6 - v / 8) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((6 - ln(v) / LN_2) * 8 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(1, "FNumber", &[
            ValueConv(|v, _| pow(2, (v / 8 - 1) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| print_f_number(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(2, "HighSpeedSync", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(3, "ExposureCompensationSet", &[
            ValueConv(|v, _| (v - 128) / 24),
            ValueConvInv(|v, _| int(v * 24 + 128.5)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(4, "WhiteBalanceSetting", &[PrintMap(&[
            (2, "Auto"),
            (4, "Daylight"),
            (5, "Fluorescent"),
            (6, "Tungsten"),
            (7, "Flash"),
            (16, "Cloudy"),
            (17, "Shade"),
            (18, "Color Temperature/Color Filter"),
            (32, "Custom 1"),
            (33, "Custom 2"),
            (34, "Custom 3"),
        ])]),
        tag(5, "WhiteBalanceFineTune", &[
            ValueConv(|v, _| if v > 128 { v - 256 } else { v.clone() }),
            ValueConvInv(|v, _| if v < 0 { v + 256 } else { v.clone() }),
        ]),
        tag(6, "ColorTemperatureSet", &[
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " K"]),
            PrintConvInv(|v, _| re!("(?i) ?K$").replace(v, "")),
        ]),
        tag(7, "ColorCompensationFilterSet", &[
            ValueConv(|v, _| if v > 128 { v - 256 } else { v.clone() }),
            ValueConvInv(|v, _| if v < 0 { v + 256 } else { v.clone() }),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(8, "CustomWB_RGBLevels", &[Format("int16u[3]")]),
        tag(11, "ColorTemperatureCustom", &[
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " K"]),
            PrintConvInv(|v, _| re!("(?i) ?K$").replace(v, "")),
        ]),
        tag(12, "ColorCompensationFilterCustom", &[
            ValueConv(|v, _| if v > 128 { v - 256 } else { v.clone() }),
            ValueConvInv(|v, _| if v < 0 { v + 256 } else { v.clone() }),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(14, "WhiteBalance", &[PrintMap(&[
            (2, "Auto"),
            (4, "Daylight"),
            (5, "Fluorescent"),
            (6, "Tungsten"),
            (7, "Flash"),
            (12, "Color Temperature"),
            (13, "Color Filter"),
            (14, "Custom"),
            (16, "Cloudy"),
            (17, "Shade"),
        ])]),
        tag(15, "FocusModeSetting", &[PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A")])]),
        tag(16, "AFAreaMode", &[PrintMap(&[(0, "Wide"), (1, "Local"), (2, "Spot")])]),
        tag(17, "AFPointSetting", &[
            Format("int16u"),
            PrintMap(&[
                (1, "Center"),
                (2, "Top"),
                (3, "Upper-right"),
                (4, "Right"),
                (5, "Lower-right"),
                (6, "Bottom"),
                (7, "Lower-left"),
                (8, "Left"),
                (9, "Upper-left"),
            ]),
        ]),
        tag(18, "FlashExposureCompSet", &[
            Description("Flash Exposure Comp. Setting"),
            ValueConv(|v, _| (v - 128) / 24),
            ValueConvInv(|v, _| int(v * 24 + 128.5)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(19, "MeteringMode", &[PrintMap(&[(1, "Multi-segment"), (2, "Center-weighted average"), (4, "Spot")])]),
        tag(20, "ISOSetting", &[
            ValueConv(|v, _| if v.truthy() { exp((v / 8 - 6) * LN_2) * 100 } else { v.clone() }),
            ValueConvInv(|v, _| if v.truthy() { 8 * (ln(v / 100) / LN_2 + 6) } else { v.clone() }),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.0f", v) } else { "Auto".into() }),
            PrintConvInv(|v, _| if re!("(?i)auto").is_match(v) { 0.into() } else { v.clone() }),
        ]),
        tag(22, "DynamicRangeOptimizerMode", &[PrintMap(&[
            (0, "Off"),
            (1, "Standard"),
            (2, "Advanced Auto"),
            (3, "Advanced Level"),
        ])]),
        tag(23, "DynamicRangeOptimizerLevel", &[]),
        tag(24, "CreativeStyle", &[PrintMap(&[
            (1, "Standard"),
            (2, "Vivid"),
            (3, "Portrait"),
            (4, "Landscape"),
            (5, "Sunset"),
            (6, "Night View/Portrait"),
            (8, "B&W"),
        ])]),
        tag(25, "Sharpness", &[
            ValueConv(|v, _| v - 10),
            ValueConvInv(|v, _| v + 10),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(26, "Contrast", &[
            ValueConv(|v, _| v - 10),
            ValueConvInv(|v, _| v + 10),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(27, "Saturation", &[
            ValueConv(|v, _| v - 10),
            ValueConvInv(|v, _| v + 10),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(31, "FlashControl", &[PrintMap(&[(0, "ADI"), (1, "Pre-flash TTL"), (2, "Manual")])]),
        tag(37, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(38, "HighISONoiseReduction", &[PrintMap(&[(0, "Off"), (1, "Low"), (2, "Normal"), (3, "High")])]),
        tag(39, "ImageStyle", &[PrintMap(&[
            (1, "Standard"),
            (2, "Vivid"),
            (3, "Portrait"),
            (4, "Landscape"),
            (5, "Sunset"),
            (7, "Night View/Portrait"),
            (8, "B&W"),
        ])]),
        tag(40, "ShutterSpeedSetting", &[
            ValueConv(|v, _| if v.truthy() { pow(2, 6 - v / 8) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((6 - ln(v) / LN_2) * 8 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(41, "ApertureSetting", &[
            ValueConv(|v, _| pow(2, (v / 8 - 1) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| print_f_number(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(60, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM)]),
        tag(61, "ImageStabilizationSetting", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(62, "FlashAction", &[PrintMap(&[
            (0, "Did not fire"),
            (1, "Fired"),
            (2, "External Flash, Did not fire"),
            (3, "External Flash, Fired"),
        ])]),
        tag(63, "Rotation", &[PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 90 CW"), (2, "Rotate 270 CW")])]),
        tag(64, "AELock", &[PrintMap(&[(1, "Off"), (2, "On")])]),
        tag(76, "FlashAction2", &[PrintMap(&[
            (1, "Fired, Autoflash"),
            (2, "Fired, Fill-flash"),
            (3, "Fired, Rear Sync"),
            (4, "Fired, Wireless"),
            (5, "Did not fire"),
            (6, "Fired, Slow Sync"),
            (17, "Fired, Autoflash, Red-eye reduction"),
            (18, "Fired, Fill-flash, Red-eye reduction"),
            (34, "Fired, Fill-flash, HSS"),
        ])]),
        tag(77, "FocusMode", &[PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A")])]),
        tag(83, "FocusStatus", &[PrintLookup(&Lookup {
            numbers: &[(0, "Not confirmed"), (4, "Not confirmed, Tracking")],
            bits: Some(&[(0, "Confirmed"), (1, "Failed"), (2, "Tracking")]),
            ..Lookup::EMPTY
        })]),
        tag(84, "SonyImageSize", &[PrintMap(&[(1, "Large"), (2, "Medium"), (3, "Small")])]),
        tag(85, "AspectRatio", &[PrintMap(&[(1, "3:2"), (2, "16:9")])]),
        tag(86, "Quality", &[PrintMap(&[
            (0, "RAW"),
            (2, "CRAW"),
            (16, "Extra Fine"),
            (32, "Fine"),
            (34, "RAW + JPEG"),
            (35, "CRAW + JPEG"),
            (48, "Standard"),
        ])]),
        tag(88, "ExposureLevelIncrements", &[PrintMap(&[(33, "1/3 EV"), (50, "1/2 EV")])]),
        tag(126, "DriveMode", &[
            Mask(0xff),
            PrintMap(&[
                (1, "Single Frame"),
                (2, "Continuous High"),
                (4, "Self-timer 10 sec"),
                (5, "Self-timer 2 sec, Mirror Lock-up"),
                (7, "Continuous Bracketing"),
                (10, "Remote Commander"),
                (11, "Continuous Self-timer"),
            ]),
        ]),
        tag(127, "FlashMode", &[PrintMap(&[
            (0, "Autoflash"),
            (2, "Rear Sync"),
            (3, "Wireless"),
            (4, "Fill-flash"),
            (5, "Flash Off"),
            (6, "Slow Sync"),
        ])]),
        tag(131, "ColorSpace", &[PrintMap(&[(5, "Adobe RGB"), (6, "sRGB")])]),
    ],
    ..TableDef::binary_rw("Sony::CameraSettings2")
};

/// ExposureProgram values in CameraSettings3.
pub static SONY_EXPOSURE_PROGRAM2: Names = &[
    (1, "Program AE"),
    (2, "Aperture-priority AE"),
    (3, "Shutter speed priority AE"),
    (4, "Manual"),
    (5, "Cont. Priority AE"),
    (16, "Auto"),
    (17, "Auto (no flash)"),
    (18, "Auto+"),
    (49, "Portrait"),
    (50, "Landscape"),
    (51, "Macro"),
    (52, "Sports"),
    (53, "Sunset"),
    (54, "Night view"),
    (55, "Night view/portrait"),
    (56, "Handheld Night Shot"),
    (57, "3D Sweep Panorama"),
    (64, "Auto 2"),
    (65, "Auto 2 (no flash)"),
    (80, "Sweep Panorama"),
    (96, "Anti Motion Blur"),
    (128, "Toy Camera"),
    (129, "Pop Color"),
    (130, "Posterization"),
    (131, "Posterization B/W"),
    (132, "Retro Photo"),
    (133, "High-key"),
    (134, "Partial Color Red"),
    (135, "Partial Color Green"),
    (136, "Partial Color Blue"),
    (137, "Partial Color Yellow"),
    (138, "High Contrast Monochrome"),
];

/// WhiteBalanceSetting values.
pub static WHITE_BALANCE_SETTING: Names = &[
    (0x10, "Auto (-3)"),
    (0x11, "Auto (-2)"),
    (0x12, "Auto (-1)"),
    (0x13, "Auto (0)"),
    (0x14, "Auto (+1)"),
    (0x15, "Auto (+2)"),
    (0x16, "Auto (+3)"),
    (0x20, "Daylight (-3)"),
    (0x21, "Daylight (-2)"),
    (0x22, "Daylight (-1)"),
    (0x23, "Daylight (0)"),
    (0x24, "Daylight (+1)"),
    (0x25, "Daylight (+2)"),
    (0x26, "Daylight (+3)"),
    (0x30, "Shade (-3)"),
    (0x31, "Shade (-2)"),
    (0x32, "Shade (-1)"),
    (0x33, "Shade (0)"),
    (0x34, "Shade (+1)"),
    (0x35, "Shade (+2)"),
    (0x36, "Shade (+3)"),
    (0x40, "Cloudy (-3)"),
    (0x41, "Cloudy (-2)"),
    (0x42, "Cloudy (-1)"),
    (0x43, "Cloudy (0)"),
    (0x44, "Cloudy (+1)"),
    (0x45, "Cloudy (+2)"),
    (0x46, "Cloudy (+3)"),
    (0x50, "Tungsten (-3)"),
    (0x51, "Tungsten (-2)"),
    (0x52, "Tungsten (-1)"),
    (0x53, "Tungsten (0)"),
    (0x54, "Tungsten (+1)"),
    (0x55, "Tungsten (+2)"),
    (0x56, "Tungsten (+3)"),
    (0x60, "Fluorescent (-3)"),
    (0x61, "Fluorescent (-2)"),
    (0x62, "Fluorescent (-1)"),
    (0x63, "Fluorescent (0)"),
    (0x64, "Fluorescent (+1)"),
    (0x65, "Fluorescent (+2)"),
    (0x66, "Fluorescent (+3)"),
    (0x70, "Flash (-3)"),
    (0x71, "Flash (-2)"),
    (0x72, "Flash (-1)"),
    (0x73, "Flash (0)"),
    (0x74, "Flash (+1)"),
    (0x75, "Flash (+2)"),
    (0x76, "Flash (+3)"),
    (0xa3, "Custom"),
    (0xf3, "Color Temperature/Color Filter"),
];

/// More Camera settings This was decoded for the A55, but it seems to apply to the following models: A33, A35, A55,
/// A450, A500, A550, A560, A580, NEX-3, NEX-5, NEX-C3 and NEX-VG10E.
pub static CAMERA_SETTINGS3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(153)],
    tags: &[
        tag(0, "ShutterSpeedSetting", &[
            ValueConv(|v, _| if v.truthy() { pow(2, 6 - v / 8) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((6 - ln(v) / LN_2) * 8 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(1, "ApertureSetting", &[
            ValueConv(|v, _| pow(2, (v / 8 - 1) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| print_f_number(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(2, "ISOSetting", &[
            ValueConv(|v, _| if v.truthy() && v < 254 { exp((v / 8 - 6) * LN_2) * 100 } else { v.clone() }),
            ValueConvInv(|v, _| if v.truthy() && v != 254 { 8 * (ln(v / 100) / LN_2 + 6) } else { v.clone() }),
            PrintLookup(&Lookup {
                numbers: &[(0, "Auto"), (254, "n/a")],
                other: Some(|v, inverse, _| if inverse { float(v).into() } else { int(v + 0.5) }),
                ..Lookup::EMPTY
            }),
        ]),
        tag(3, "ExposureCompensationSet", &[
            ValueConv(|v, _| (v - 128) / 24),
            ValueConvInv(|v, _| int(v * 24 + 128.5)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(4, "DriveModeSetting", &[
            PrintHex,
            PrintMap(&[
                (0x10, "Single Frame"),
                (0x21, "Continuous High"),
                (0x22, "Continuous Low"),
                (0x30, "Speed Priority Continuous"),
                (0x51, "Self-timer 10 sec"),
                (0x52, "Self-timer 2 sec, Mirror Lock-up"),
                (0x71, "Continuous Bracketing 0.3 EV"),
                (0x75, "Continuous Bracketing 0.7 EV"),
                (0x91, "White Balance Bracketing Low"),
                (0x92, "White Balance Bracketing High"),
                (0xc0, "Remote Commander"),
            ]),
        ]),
        tag(5, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM2)]),
        tag(6, "FocusModeSetting", &[PrintMap(&[
            (17, "AF-S"),
            (18, "AF-C"),
            (19, "AF-A"),
            (32, "Manual"),
            (48, "DMF"),
        ])]),
        tag(7, "MeteringMode", &[PrintMap(&[(1, "Multi-segment"), (2, "Center-weighted average"), (3, "Spot")])]),
        tag(9, "SonyImageSize", &[PrintMap(&[
            (21, "Large (3:2)"),
            (22, "Medium (3:2)"),
            (23, "Small (3:2)"),
            (25, "Large (16:9)"),
            (26, "Medium (16:9)"),
            (27, "Small (16:9)"),
        ])]),
        tag(10, "AspectRatio", &[PrintMap(&[(4, "3:2"), (8, "16:9")])]),
        tag(11, "Quality", &[PrintMap(&[(2, "RAW"), (4, "RAW + JPEG"), (6, "Fine"), (7, "Standard")])]),
        tag(12, "DynamicRangeOptimizerSetting", &[PrintMap(&[(1, "Off"), (16, "On (Auto)"), (17, "On (Manual)")])]),
        tag(13, "DynamicRangeOptimizerLevel", &[]),
        tag(14, "ColorSpace", &[PrintMap(&[(1, "sRGB"), (2, "Adobe RGB")])]),
        tag(15, "CreativeStyleSetting", &[PrintMap(&[
            (16, "Standard"),
            (32, "Vivid"),
            (64, "Portrait"),
            (80, "Landscape"),
            (96, "B&W"),
            (160, "Sunset"),
        ])]),
        tag(16, "ContrastSetting", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(17, "SaturationSetting", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(18, "SharpnessSetting", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(22, "WhiteBalanceSetting", &[PrintHex, PrintMap(WHITE_BALANCE_SETTING)]),
        tag(23, "ColorTemperatureSetting", &[
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " K"]),
            PrintConvInv(|v, _| re!("(?i) ?K$").replace(v, "")),
        ]),
        tag(24, "ColorCompensationFilterSet", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(25, "CustomWB_RGBLevels", &[Format("int16uRev[3]")]),
        tag(32, "FlashMode", &[PrintMap(&[
            (1, "Flash Off"),
            (16, "Autoflash"),
            (17, "Fill-flash"),
            (18, "Slow Sync"),
            (19, "Rear Sync"),
            (20, "Wireless"),
        ])]),
        tag(33, "FlashControl", &[PrintMap(&[(1, "ADI Flash"), (2, "Pre-flash TTL")])]),
        tag(35, "FlashExposureCompSet", &[
            Description("Flash Exposure Comp. Setting"),
            ValueConv(|v, _| (v - 128) / 24),
            ValueConvInv(|v, _| int(v * 24 + 128.5)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(36, "AFAreaMode", &[PrintMap(&[(1, "Wide"), (2, "Spot"), (3, "Local"), (4, "Flexible")])]),
        tag(37, "LongExposureNoiseReduction", &[PrintMap(&[(1, "Off"), (16, "On")])]),
        tag(38, "HighISONoiseReduction", &[PrintMap(&[(16, "Low"), (17, "High"), (19, "Auto")])]),
        tag(39, "SmileShutterMode", &[PrintMap(&[(17, "Slight Smile"), (18, "Normal Smile"), (19, "Big Smile")])]),
        tag(40, "RedEyeReduction", &[PrintMap(&[(1, "Off"), (16, "On")])]),
        tag(45, "HDRSetting", &[PrintMap(&[(1, "Off"), (16, "On (Auto)"), (17, "On (Manual)")])]),
        tag(46, "HDRLevel", &[PrintMap(&[
            (33, "1 EV"),
            (34, "1.5 EV"),
            (35, "2 EV"),
            (36, "2.5 EV"),
            (37, "3 EV"),
            (38, "3.5 EV"),
            (39, "4 EV"),
            (40, "5 EV"),
            (41, "6 EV"),
        ])]),
        tag(47, "ViewingMode", &[PrintMap(&[
            (16, "ViewFinder"),
            (33, "Focus Check Live View"),
            (34, "Quick AF Live View"),
        ])]),
        tag(48, "FaceDetection", &[PrintMap(&[(1, "Off"), (16, "On")])]),
        tag(49, "SmileShutter", &[PrintMap(&[(1, "Off"), (16, "On")])]),
        tag(50, "SweepPanoramaSize", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(1, "Standard"), (2, "Wide")]),
        ]),
        tag(51, "SweepPanoramaDirection", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(1, "Right"), (2, "Left"), (3, "Up"), (4, "Down")]),
        ]),
        tag(52, "DriveMode", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintHex,
            PrintMap(&[
                (0x10, "Single Frame"),
                (0x21, "Continuous High"),
                (0x22, "Continuous Low"),
                (0x30, "Speed Priority Continuous"),
                (0x51, "Self-timer 10 sec"),
                (0x52, "Self-timer 2 sec, Mirror Lock-up"),
                (0x71, "Continuous Bracketing 0.3 EV"),
                (0x75, "Continuous Bracketing 0.7 EV"),
                (0x91, "White Balance Bracketing Low"),
                (0x92, "White Balance Bracketing High"),
                (0xc0, "Remote Commander"),
                (0xd1, "Continuous - HDR"),
                (0xd2, "Continuous - Multi Frame NR"),
                (0xd3, "Continuous - Handheld Night Shot"),
                (0xd4, "Continuous - Anti Motion Blur"),
                (0xd5, "Continuous - Sweep Panorama"),
                (0xd6, "Continuous - 3D Sweep Panorama"),
            ]),
        ]),
        tag(53, "MultiFrameNoiseReduction", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (1, "Off"), (16, "On"), (255, "None")]),
        ]),
        tag(54, "LiveViewAFSetting", &[
            Condition(|cx| !re!("^(NEX-|DSLR-(A450|A500|A550)$)").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (1, "Phase-detect AF"), (2, "Contrast AF")]),
        ]),
        tag(56, "PanoramaSize3D", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Description("3D Panorama Size"),
            PrintMap(&[(0, "n/a"), (1, "Standard"), (2, "Wide"), (3, "16:9")]),
        ]),
        tag(131, "AFButtonPressed", &[
            Condition(|cx| !re!("^(NEX-|DSLR-(A450|A500|A550)$)").is_match(cx.model())),
            PrintMap(&[(1, "No"), (16, "Yes")]),
        ]),
        tag(132, "LiveViewMetering", &[
            Condition(|cx| !re!("^(NEX-|DSLR-(A450|A500|A550)$)").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (16, "40 Segment"), (32, "1200-zone Evaluative")]),
        ]),
        tag(133, "ViewingMode2", &[
            Condition(|cx| !re!("^(NEX-|DSLR-(A450|A500|A550)$)").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (16, "Viewfinder"), (33, "Focus Check Live View"), (34, "Quick AF Live View")]),
        ]),
        tag(134, "AELock", &[
            Condition(|cx| !re!("^(NEX-|DSLR-(A450|A500|A550)$)").is_match(cx.model())),
            PrintMap(&[(1, "On"), (2, "Off")]),
        ]),
        tag(135, "FlashStatusBuilt-in", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
            PrintMap(&[(1, "Off"), (2, "On")]),
        ]),
        tag(136, "FlashStatusExternal", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
            PrintMap(&[(1, "None"), (2, "Off"), (3, "On")]),
        ]),
        tag(139, "LiveViewFocusMode", &[
            Condition(|cx| !re!("^(NEX-|DSLR-(A450|A500|A550)$)").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (1, "AF"), (16, "Manual")]),
        ]),
        tag(153, "LensMount", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            DataMember("LensMount"),
            RawConv(|v, cx| cx.keep("LensMount", v)),
            PrintMap(&[(1, "Unknown"), (16, "A-mount"), (17, "E-mount")]),
        ]),
        tag(268, "SequenceNumber", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintLookup(&Lookup {
                numbers: &[(0, "Single"), (255, "n/a")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(276, "FolderNumber", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Format("int32u"),
            Mask(0xffc000),
            PrintConv(|v, _| sprintf!("%.3d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(512, "ShotNumberSincePowerUp2", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Format("int32u"),
        ]),
        tag(643, "AFButtonPressed", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(1, "No"), (16, "Yes")]),
        ]),
        tag(644, "LiveViewMetering", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (16, "40 Segment"), (32, "1200-zone Evaluative")]),
        ]),
        tag(645, "ViewingMode2", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (16, "Viewfinder"), (33, "Focus Check Live View"), (34, "Quick AF Live View")]),
        ]),
        tag(646, "AELock", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(1, "On"), (2, "Off")]),
        ]),
        tag(647, "FlashStatusBuilt-in", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(1, "Off"), (2, "On")]),
        ]),
        tag(648, "FlashStatusExternal", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(1, "None"), (2, "Off"), (3, "On")]),
        ]),
        tag(651, "LiveViewFocusMode", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (1, "AF"), (16, "Manual")]),
        ]),
        tag(780, "SequenceNumber", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintLookup(&Lookup {
                numbers: &[(0, "Single"), (255, "n/a")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(788, "ImageNumber", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Format("int16u"),
            Mask(0x3fff),
            PrintConv(|v, _| sprintf!("%.4d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(790, "FolderNumber", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Format("int16u"),
            Mask(0x3ff),
            PrintConv(|v, _| sprintf!("%.3d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1008, "LensE-mountVersion", &[
            Condition(|cx| cx.model().starts_with("NEX-")),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%x.%.2x", v >> 8, v & 0xff)),
            PrintConvInv(lens_e_mount_version_print_inv),
        ]),
        tag(1011, "LensFirmwareVersion", &[
            Condition(|cx| cx.model().starts_with("NEX-")),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("Ver.%.2x.%.3d", v >> 8, v & 0xff)),
        ]),
        tag(1015, "LensType2", &[
            Condition(|cx| cx.model().starts_with("NEX-") && cx.get("LensMount") != 1),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(1024, "ImageNumber", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Format("int16u"),
            Mask(0x3fff),
            PrintConv(|v, _| sprintf!("%.4d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1026, "FolderNumber", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Format("int16u"),
            Mask(0x3ff),
            PrintConv(|v, _| sprintf!("%.3d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("276.1", "ImageNumber", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            Format("int32u"),
            Mask(0x3fff),
            PrintConv(|v, _| sprintf!("%.4d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::binary_rw("Sony::CameraSettings3")
};

/// Camera settings for other models.
pub static CAMERA_SETTINGS_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary_rw("Sony::CameraSettingsUnknown")
};

/// Composite Sony tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Camera"],
    tags: &[
        key("FocusDistance", "", &[
            Require(&[(0, "Sony:FocusPosition"), (1, "FocalLength")]),
            ValueConv(|v, cx| if v >= 128 { "inf".into() } else { v * &cx.val[1] / 1000 }),
            PrintConv(|v, _| if v == "inf" { v.clone() } else { cat![v, " m"] }),
        ]),
        key("FocusDistance2", "", &[
            Require(&[(0, "Sony:FocusPosition2"), (1, "FocalLengthIn35mmFormat")]),
            ValueConv(|v, cx| {
                if !v.truthy() {
                    return Undef;
                }
                if v >= 255 {
                    return "inf".into();
                }
                (pow(2, v / 16 - 5) + 1) * &cx.val[1] / 1000
            }),
            PrintConv(|v, _| if v == "inf" { v.clone() } else { sprintf!("%.4g m", v) }),
        ]),
        key("GPSDateTime", "", &[
            Description("GPS Date/Time"),
            Group2("Time"),
            Require(&[(0, "Sony:GPSDateStamp"), (1, "Sony:GPSTimeStamp")]),
            SubDoc,
            ValueConv(|_, cx| cat![cx.val[0], " ", cx.val[1], "Z"]),
            PrintConv(print_date),
        ]),
        key("GPSLatitude", "", &[
            Group2("Location"),
            Require(&[(0, "Sony:GPSLatitude"), (1, "Sony:GPSLatitudeRef")]),
            SubDoc,
            ValueConv(|_, cx| if re!("(?i)^S").is_match(&cx.val[1]) { -&cx.val[0] } else { cx.val[0].clone() }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("GPSLongitude", "", &[
            Group2("Location"),
            Require(&[(0, "Sony:GPSLongitude"), (1, "Sony:GPSLongitudeRef")]),
            SubDoc,
            ValueConv(|_, cx| if re!("(?i)^W").is_match(&cx.val[1]) { -&cx.val[0] } else { cx.val[0].clone() }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        key("HiddenData", "", &[
            Require(&[(0, "Sony:HiddenDataOffset"), (1, "Sony:HiddenDataLength")]),
            RawConv(hidden_data),
        ]),
    ],
    ..TableDef::new("Sony::Composite")
};

/// "SEMC MS" maker notes.
pub static ERICSSON: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0201, "PreviewImageStart", &[
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            IsOffset,
            MakerPreview,
            OffsetPair(514),
        ]),
        tag(0x0202, "PreviewImageLength", &[
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(513),
        ]),
        tag(0x2000, "MakerNoteVersion", &[Count(4), Writable("undef")]),
    ],
    ..TableDef::new("Sony::Ericsson")
};

/// Extra hardware information.
pub static EXTRA_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(1, "BatteryTemperature", &[
            ValueConv(|v, _| (v - 32) / 1.8),
            ValueConvInv(|v, _| v * 1.8 + 32),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
            PrintConvInv(|v, _| re!(r"\s*C").replace(v, "")),
        ]),
        tag(2, "BatteryUnknown", &[
            Unknown,
            Format("undef[4]"),
            ValueConv(|v, _| unpack("CvC", swap_bytes(v))[1].clone()),
        ]),
        tag(8, "BatteryVoltage", &[
            Unknown,
            Format("undef[4]"),
            ValueConv(|v, _| &unpack("CvC", swap_bytes(v))[1] / 118),
            PrintConv(|v, _| sprintf!("%.2f V", v)),
        ]),
        tag(10, "ImageStabilization2", &[
            Unknown,
            PrintMap(&[(191, "On (191)"), (207, "On (207)"), (210, "On (210)"), (213, "On"), (246, "Off")]),
        ]),
        tag(12, "BatteryLevel", &[PrintConv(|v, _| cat![v, "%"]), PrintConvInv(|v, _| re!(r"\s*%").replace(v, ""))]),
        tag(26, "ExtraInfoVersion", &[
            Format("int8u[4]"),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
    ],
    ..TableDef::binary_rw("Sony::ExtraInfo")
};

/// Extra hardware information.
pub static EXTRA_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(4, "BatteryLevel", &[PrintConv(|v, _| cat![v, "%"]), PrintConvInv(|v, _| re!(r"\s*%").replace(v, ""))]),
        tag(18, "ImageStabilization", &[PrintMap(&[(0, "Off"), (64, "On")])]),
    ],
    ..TableDef::binary_rw("Sony::ExtraInfo2")
};

/// Extra hardware information.
pub static EXTRA_INFO3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "BatteryUnknown", &[Unknown, Format("int16u")]),
        tag(2, "BatteryTemperature", &[
            ValueConv(|v, _| (v - 32) / 1.8),
            ValueConvInv(|v, _| v * 1.8 + 32),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
            PrintConvInv(|v, _| re!(r"\s*C").replace(v, "")),
        ]),
        tag(4, "BatteryLevel", &[PrintConv(|v, _| cat![v, "%"]), PrintConvInv(|v, _| re!(r"\s*%").replace(v, ""))]),
        tag(6, "BatteryVoltage1", &[
            Condition(|cx| !re!(r"^(NEX-(3|5|5C|C3|VG10|VG10E))\b").is_match(cx.model())),
            Format("int16u"),
            ValueConv(|v, _| v / 128),
            ValueConvInv(|v, _| v * 128),
            PrintConv(|v, _| sprintf!("%.2f V", v)),
            PrintConvInv(|v, _| re!(r"\s*V").replace(v, "")),
        ]),
        tag(8, "BatteryVoltage2", &[
            Condition(|cx| !re!(r"^(NEX-(3|5|5C|C3|VG10|VG10E))\b").is_match(cx.model())),
            Format("int16u"),
            ValueConv(|v, _| v / 128),
            ValueConvInv(|v, _| v * 128),
            PrintConv(|v, _| sprintf!("%.2f V", v)),
            PrintConvInv(|v, _| re!(r"\s*V").replace(v, "")),
        ]),
        tag(17, "ImageStabilization", &[
            Condition(|cx| !re!(r"^(NEX-(3|5|5C|C3|VG10|VG10E))\b").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (64, "On")]),
        ]),
        choice(id(20), &[
            info("BatteryState", &[
                Condition(|cx| cx.model().starts_with("SLT-")),
                PrintMap(&[(1, "Empty"), (2, "Low"), (3, "Half full"), (4, "Almost full"), (5, "Full")]),
            ]),
            info("ExposureProgram", &[
                Condition(|cx| re!(r"^DSLR-(A450|A500|A550)\b").is_match(cx.model())),
                Priority(0),
                PrintMap(&[
                    (241, "Landscape"),
                    (243, "Aperture-priority AE"),
                    (245, "Portrait"),
                    (246, "Auto"),
                    (247, "Program AE"),
                    (249, "Macro"),
                    (252, "Sunset"),
                    (253, "Sports"),
                    (255, "Manual"),
                ]),
            ]),
            info("ModeDialPosition", &[
                Condition(|cx| cx.model().starts_with("DSLR-")),
                PrintMap(&[
                    (248, "No Flash"),
                    (249, "Aperture-priority AE"),
                    (250, "SCN"),
                    (251, "Shutter speed priority AE"),
                    (252, "Auto"),
                    (253, "Program AE"),
                    (254, "Panorama"),
                    (255, "Manual"),
                ]),
            ]),
        ]),
        choice(id(22), &[
            info("MemoryCardConfiguration", &[
                Condition(|cx| cx.model().starts_with("DSLR-")),
                PrintMap(&[
                    (244, "MemoryStick in use, SD card present"),
                    (245, "MemoryStick in use, SD slot empty"),
                    (252, "SD card in use, MemoryStick present"),
                    (254, "SD card in use, MemoryStick slot empty"),
                ]),
            ]),
            info("CameraOrientation", &[
                Condition(|cx| re!(r"^(NEX-(3|5|5C|C3|VG10|VG10E))\b").is_match(cx.model())),
                Mask(0xc0),
                PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 90 CW"), (2, "Rotate 270 CW"), (3, "Rotate 180")]),
            ]),
        ]),
        tag(24, "CameraOrientation", &[
            Condition(|cx| !re!(r"^(NEX-(3|5|5C|C3|VG10|VG10E))\b").is_match(cx.model())),
            Mask(0x30),
            PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 90 CW"), (2, "Rotate 270 CW"), (3, "Rotate 180")]),
        ]),
    ],
    ..TableDef::binary_rw("Sony::ExtraInfo3")
};

pub static FACE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "FacesDetected", &[
            Format("int16s"),
            DataMember("FacesDetected"),
            RawConv(|v, cx| {
                cx.set("FacesDetected", if v == -1 { 0.into() } else { v.clone() });
                v.clone()
            }),
            PrintLookup(&Lookup { numbers: &[(-1, "n/a")], other: Some(|v, _, _| v.clone()), ..Lookup::EMPTY }),
        ]),
        tag(1, "Face1Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 1),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(6, "Face2Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 2),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(11, "Face3Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 3),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(16, "Face4Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 4),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(21, "Face5Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 5),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(26, "Face6Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 6),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(31, "Face7Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 7),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(36, "Face8Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 8),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
    ],
    ..TableDef::binary_rw("Sony::FaceInfo")
};

pub static FACE_INFO1: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "Face1Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 1, v))]),
        tag(32, "Face2Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 2, v))]),
        tag(64, "Face3Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 3, v))]),
        tag(96, "Face4Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 4, v))]),
        tag(128, "Face5Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 5, v))]),
        tag(160, "Face6Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 6, v))]),
        tag(192, "Face7Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 7, v))]),
        tag(224, "Face8Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 8, v))]),
    ],
    ..TableDef::binary_rw("Sony::FaceInfo1")
};

pub static FACE_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "Face1Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 1, v))]),
        tag(37, "Face2Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 2, v))]),
        tag(74, "Face3Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 3, v))]),
        tag(111, "Face4Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 4, v))]),
        tag(148, "Face5Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 5, v))]),
        tag(185, "Face6Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 6, v))]),
        tag(222, "Face7Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 7, v))]),
        tag(259, "Face8Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 8, v))]),
    ],
    ..TableDef::binary_rw("Sony::FaceInfo2")
};

pub static FACE_INFO_A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(2), id(3), id(8)],
    tags: &[
        tag(2, "FaceTest2", &[
            Hidden,
            DataMember("FaceTest2"),
            RawConv(|v, cx| {
                cx.set("FaceTest2", v);
                unless(cx.option("Unknown") < 2, v)
            }),
        ]),
        tag(3, "FacesDetected", &[
            DataMember("FacesDetected"),
            RawConv(|v, cx| {
                cx.set("FacesDetected", if v > 8 { 0.into() } else { v.clone() });
                v.clone()
            }),
            ValueConv(|v, _| if v > 8 { 0.into() } else { v.clone() }),
        ]),
        tag(8, "FaceTest8", &[
            Hidden,
            DataMember("FaceTest8"),
            RawConv(|v, cx| {
                cx.set("FaceTest8", v);
                unless(cx.option("Unknown") < 2, v)
            }),
        ]),
        tag(11, "PotentialFace1Position", &[
            Condition(|cx| {
                cx.get("FacesDetected") >= 1
                    || cx.get("FaceTest8") > 0 && (cx.get("FaceTest2") == 1 || cx.get("FaceTest2") == 257)
            }),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(21, "PotentialFace2Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 2 || cx.get("FacesDetected") == 1 && cx.get("FaceTest8") > 0),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(31, "PotentialFace3Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 3 || cx.get("FacesDetected") == 2 && cx.get("FaceTest8") > 0),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(41, "PotentialFace4Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 4 || cx.get("FacesDetected") == 3 && cx.get("FaceTest8") > 0),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(51, "PotentialFace5Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 5 || cx.get("FacesDetected") == 4 && cx.get("FaceTest8") > 0),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(61, "PotentialFace6Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 6 || cx.get("FacesDetected") == 5 && cx.get("FaceTest8") > 0),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(71, "PotentialFace7Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 7 || cx.get("FacesDetected") == 6 && cx.get("FaceTest8") > 0),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(81, "PotentialFace8Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 8 || cx.get("FacesDetected") == 7 && cx.get("FaceTest8") > 0),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(91, "Face1Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 1),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(101, "Face2Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 2),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(111, "Face3Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 3),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
        tag(121, "Face4Position", &[
            Condition(|cx| cx.get("FacesDetected") >= 4),
            Format("int16u[4]"),
            ValueConv(face1_position_value),
            ValueConvInv(face1_position_value_inv),
        ]),
    ],
    ..TableDef::binary_rw("Sony::FaceInfoA")
};

/// White balance and other camera information.
pub static FOCUS_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        choice(id(14), &[
            info("DriveMode2", &[
                Condition(|cx| re!("^DSLR-A(230|290|330|380|390)$").is_match(cx.model())),
                ValueConvInv(|v, _| v.clone()),
                PrintHex,
                PrintMap(&[
                    (1, "Single Frame"),
                    (2, "Continuous High"),
                    (4, "Self-timer 10 sec"),
                    (5, "Self-timer 2 sec, Mirror Lock-up"),
                    (7, "Continuous Bracketing"),
                    (0xa, "Remote Commander"),
                    (0xb, "Continuous Self-timer"),
                ]),
            ]),
            info("DriveMode2", &[
                ValueConvInv(|v, _| v.clone()),
                PrintHex,
                PrintMap(&[
                    (1, "Single Frame"),
                    (2, "Continuous High"),
                    (4, "Self-timer 10 sec"),
                    (5, "Self-timer 2 sec, Mirror Lock-up"),
                    (6, "Single-frame Bracketing"),
                    (7, "Continuous Bracketing"),
                    (0xa, "Remote Commander"),
                    (0xb, "Mirror Lock-up"),
                    (0x12, "Continuous Low"),
                    (0x18, "White Balance Bracketing Low"),
                    (0x19, "D-Range Optimizer Bracketing Low"),
                    (0x28, "White Balance Bracketing High"),
                    (0x29, "D-Range Optimizer Bracketing High"),
                ]),
            ]),
        ]),
        tag(16, "Rotation", &[PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 270 CW"), (2, "Rotate 90 CW")])]),
        tag(20, "ImageStabilizationSetting", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(21, "DynamicRangeOptimizerMode", &[PrintMap(&[
            (0, "Off"),
            (1, "Standard"),
            (2, "Advanced Auto"),
            (3, "Advanced Level"),
        ])]),
        tag(43, "BracketShotNumber", &[]),
        tag(44, "WhiteBalanceBracketing", &[PrintMap(&[(0, "Off"), (1, "Low"), (2, "High")])]),
        tag(45, "BracketShotNumber2", &[]),
        tag(46, "DynamicRangeOptimizerBracket", &[PrintMap(&[(0, "Off"), (1, "Low"), (2, "High")])]),
        tag(47, "ExposureBracketShotNumber", &[]),
        tag(63, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM)]),
        tag(65, "CreativeStyle", &[PrintMap(&[
            (1, "Standard"),
            (2, "Vivid"),
            (3, "Portrait"),
            (4, "Landscape"),
            (5, "Sunset"),
            (6, "Night View/Portrait"),
            (8, "B&W"),
            (9, "Adobe RGB"),
            (11, "Neutral"),
            (12, "Clear"),
            (13, "Deep"),
            (14, "Light"),
            (15, "Autumn Leaves"),
            (16, "Sepia"),
        ])]),
        tag(109, "ISOSetting", &[
            ValueConv(|v, _| if v.truthy() { exp((v / 8 - 6) * LN_2) * 100 } else { v.clone() }),
            ValueConvInv(|v, _| if v.truthy() { 8 * (ln(v / 100) / LN_2 + 6) } else { v.clone() }),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.0f", v) } else { "Auto".into() }),
            PrintConvInv(|v, _| if re!("(?i)auto").is_match(v) { 0.into() } else { v.clone() }),
        ]),
        tag(111, "ISO", &[
            ValueConv(|v, _| if v.truthy() { exp((v / 8 - 6) * LN_2) * 100 } else { v.clone() }),
            ValueConvInv(|v, _| if v.truthy() { 8 * (ln(v / 100) / LN_2 + 6) } else { v.clone() }),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.0f", v) } else { "Auto".into() }),
            PrintConvInv(|v, _| if re!("(?i)auto").is_match(v) { 0.into() } else { v.clone() }),
        ]),
        tag(119, "DynamicRangeOptimizerMode", &[PrintMap(&[
            (0, "Off"),
            (1, "Standard"),
            (2, "Advanced Auto"),
            (3, "Advanced Level"),
        ])]),
        tag(121, "DynamicRangeOptimizerLevel", &[]),
        tag(2118, "ShutterCount", &[
            Condition(|cx| re!("^DSLR-A(230|290|330|380|390|850|900)$").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(2491, "FocusPosition", &[Condition(|cx| {
            re!("^DSLR-A(200|230|290|300|330|350|380|390|700|850|900)$").is_match(cx.model())
        })]),
        tag(4368, "TiffMeteringImage", &[Format("undef[9600]"), ValueConv(tiff_metering_image)]),
    ],
    ..TableDef::binary_rw("Sony::FocusInfo")
};

/// Hidden information.
pub static HIDDEN_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    is_offset: &[id(0)],
    tags: &[
        tag(0, "HiddenDataOffset", &[WriteGroup("MakerNotes"), DataTag("HiddenData"), IsOffset, OffsetPair(1)]),
        tag(1, "HiddenDataLength", &[WriteGroup("MakerNotes"), DataTag("HiddenData"), OffsetPair(0)]),
    ],
    ..TableDef::binary_rw("Sony::HiddenInfo")
};

pub static ISO_SETTING2010: Names = &[
    (0, "Auto"),
    (5, "25"),
    (7, "40"),
    (8, "50"),
    (9, "64"),
    (10, "80"),
    (11, "100"),
    (12, "125"),
    (13, "160"),
    (14, "200"),
    (15, "250"),
    (16, "320"),
    (17, "400"),
    (18, "500"),
    (19, "640"),
    (20, "800"),
    (21, "1000"),
    (22, "1250"),
    (23, "1600"),
    (24, "2000"),
    (25, "2500"),
    (26, "3200"),
    (27, "4000"),
    (28, "5000"),
    (29, "6400"),
    (30, "8000"),
    (31, "10000"),
    (32, "12800"),
    (33, "16000"),
    (34, "20000"),
    (35, "25600"),
    (36, "32000"),
    (37, "40000"),
    (38, "51200"),
    (39, "64000"),
    (40, "80000"),
    (41, "102400"),
    (42, "128000"),
    (43, "160000"),
    (44, "204800"),
    (45, "256000"),
    (46, "320000"),
    (47, "409600"),
];

pub static ISO_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "ISOSetting", &[ValueLookup(&Lookup { numbers: ISO_SETTING2010, ..Lookup::EMPTY })]),
        tag(2, "ISOAutoMin", &[ValueLookup(&Lookup { numbers: ISO_SETTING2010, ..Lookup::EMPTY })]),
        tag(4, "ISOAutoMax", &[ValueLookup(&Lookup { numbers: ISO_SETTING2010, ..Lookup::EMPTY })]),
    ],
    ..TableDef::binary_rw("Sony::ISOInfo")
};

pub static SONY_LENS_TYPES: Lookup = Lookup {
    numbers: &[
        (0, "Minolta AF 28-85mm F3.5-4.5 New"),
        (1, "Minolta AF 80-200mm F2.8 HS-APO G"),
        (2, "Minolta AF 28-70mm F2.8 G"),
        (3, "Minolta AF 28-80mm F4-5.6"),
        (4, "Minolta AF 85mm F1.4G"),
        (5, "Minolta AF 35-70mm F3.5-4.5 [II]"),
        (6, "Minolta AF 24-85mm F3.5-4.5 [New]"),
        (7, "Minolta AF 100-300mm F4.5-5.6 APO [New] or 100-400mm or Sigma Lens"),
        (8, "Minolta AF 70-210mm F4.5-5.6 [II]"),
        (9, "Minolta AF 50mm F3.5 Macro"),
        (10, "Minolta AF 28-105mm F3.5-4.5 [New]"),
        (11, "Minolta AF 300mm F4 HS-APO G"),
        (12, "Minolta AF 100mm F2.8 Soft Focus"),
        (13, "Minolta AF 75-300mm F4.5-5.6 (New or II)"),
        (14, "Minolta AF 100-400mm F4.5-6.7 APO"),
        (15, "Minolta AF 400mm F4.5 HS-APO G"),
        (16, "Minolta AF 17-35mm F3.5 G"),
        (17, "Minolta AF 20-35mm F3.5-4.5"),
        (18, "Minolta AF 28-80mm F3.5-5.6 II"),
        (19, "Minolta AF 35mm F1.4 G"),
        (20, "Minolta/Sony 135mm F2.8 [T4.5] STF"),
        (22, "Minolta AF 35-80mm F4-5.6 II"),
        (23, "Minolta AF 200mm F4 Macro APO G"),
        (24, "Minolta/Sony AF 24-105mm F3.5-4.5 (D) or Sigma or Tamron Lens"),
        (25, "Minolta AF 100-300mm F4.5-5.6 APO (D) or Sigma Lens"),
        (27, "Minolta AF 85mm F1.4 G (D)"),
        (28, "Minolta/Sony AF 100mm F2.8 Macro (D) or Tamron Lens"),
        (29, "Minolta/Sony AF 75-300mm F4.5-5.6 (D)"),
        (30, "Minolta AF 28-80mm F3.5-5.6 (D) or Sigma Lens"),
        (31, "Minolta/Sony AF 50mm F2.8 Macro (D) or F3.5"),
        (32, "Minolta/Sony AF 300mm F2.8 G or 1.5x Teleconverter"),
        (33, "Minolta/Sony AF 70-200mm F2.8 G"),
        (35, "Minolta AF 85mm F1.4 G (D) Limited"),
        (36, "Minolta AF 28-100mm F3.5-5.6 (D)"),
        (38, "Minolta AF 17-35mm F2.8-4 (D)"),
        (39, "Minolta AF 28-75mm F2.8 (D)"),
        (40, "Minolta/Sony AF DT 18-70mm F3.5-5.6 (D)"),
        (41, "Minolta/Sony AF DT 11-18mm F4.5-5.6 (D) or Tamron Lens"),
        (42, "Minolta/Sony AF DT 18-200mm F3.5-6.3 (D)"),
        (43, "Sony 35mm F1.4 G (SAL35F14G)"),
        (44, "Sony 50mm F1.4 (SAL50F14)"),
        (45, "Carl Zeiss Planar T* 85mm F1.4 ZA (SAL85F14Z)"),
        (46, "Carl Zeiss Vario-Sonnar T* DT 16-80mm F3.5-4.5 ZA (SAL1680Z)"),
        (47, "Carl Zeiss Sonnar T* 135mm F1.8 ZA (SAL135F18Z)"),
        (48, "Carl Zeiss Vario-Sonnar T* 24-70mm F2.8 ZA SSM (SAL2470Z) or Other Lens"),
        (49, "Sony DT 55-200mm F4-5.6 (SAL55200)"),
        (50, "Sony DT 18-250mm F3.5-6.3 (SAL18250)"),
        (51, "Sony DT 16-105mm F3.5-5.6 (SAL16105)"),
        (52, "Sony 70-300mm F4.5-5.6 G SSM (SAL70300G) or G SSM II or Tamron Lens"),
        (53, "Sony 70-400mm F4-5.6 G SSM (SAL70400G)"),
        (54, "Carl Zeiss Vario-Sonnar T* 16-35mm F2.8 ZA SSM (SAL1635Z) or ZA SSM II"),
        (55, "Sony DT 18-55mm F3.5-5.6 SAM (SAL1855) or SAM II"),
        (56, "Sony DT 55-200mm F4-5.6 SAM (SAL55200-2)"),
        (57, "Sony DT 50mm F1.8 SAM (SAL50F18) or Tamron Lens or Commlite CM-EF-NEX adapter"),
        (58, "Sony DT 30mm F2.8 Macro SAM (SAL30M28)"),
        (59, "Sony 28-75mm F2.8 SAM (SAL2875)"),
        (60, "Carl Zeiss Distagon T* 24mm F2 ZA SSM (SAL24F20Z)"),
        (61, "Sony 85mm F2.8 SAM (SAL85F28)"),
        (62, "Sony DT 35mm F1.8 SAM (SAL35F18)"),
        (63, "Sony DT 16-50mm F2.8 SSM (SAL1650)"),
        (64, "Sony 500mm F4 G SSM (SAL500F40G)"),
        (65, "Sony DT 18-135mm F3.5-5.6 SAM (SAL18135)"),
        (66, "Sony 300mm F2.8 G SSM II (SAL300F28G2)"),
        (67, "Sony 70-200mm F2.8 G SSM II (SAL70200G2)"),
        (68, "Sony DT 55-300mm F4.5-5.6 SAM (SAL55300)"),
        (69, "Sony 70-400mm F4-5.6 G SSM II (SAL70400G2)"),
        (70, "Carl Zeiss Planar T* 50mm F1.4 ZA SSM (SAL50F14Z)"),
        (128, "Tamron or Sigma Lens (128)"),
        (129, "Tamron Lens (129)"),
        (131, "Tamron 20-40mm F2.7-3.5 SP Aspherical IF"),
        (135, "Vivitar 28-210mm F3.5-5.6"),
        (136, "Tokina EMZ M100 AF 100mm F3.5"),
        (137, "Cosina 70-210mm F2.8-4 AF"),
        (138, "Soligor 19-35mm F3.5-4.5"),
        (139, "Tokina AF 28-300mm F4-6.3"),
        (142, "Cosina AF 70-300mm F4.5-5.6 MC"),
        (146, "Voigtlander Macro APO-Lanthar 125mm F2.5 SL"),
        (194, "Tamron SP AF 17-50mm F2.8 XR Di II LD Aspherical [IF]"),
        (202, "Tamron SP AF 70-200mm F2.8 Di LD [IF] Macro"),
        (203, "Tamron SP 70-200mm F2.8 Di USD"),
        (204, "Tamron SP 24-70mm F2.8 Di USD"),
        (212, "Tamron 28-300mm F3.5-6.3 Di PZD"),
        (213, "Tamron 16-300mm F3.5-6.3 Di II PZD Macro"),
        (214, "Tamron SP 150-600mm F5-6.3 Di USD"),
        (215, "Tamron SP 15-30mm F2.8 Di USD"),
        (216, "Tamron SP 45mm F1.8 Di USD"),
        (217, "Tamron SP 35mm F1.8 Di USD"),
        (218, "Tamron SP 90mm F2.8 Di Macro 1:1 USD (F017)"),
        (220, "Tamron SP 150-600mm F5-6.3 Di USD G2"),
        (224, "Tamron SP 90mm F2.8 Di Macro 1:1 USD (F004)"),
        (255, "Tamron Lens (255)"),
        (1868, "Sigma MC-11 SA-E Mount Converter with not-supported Sigma lens"),
        (2550, "Minolta AF 50mm F1.7"),
        (2551, "Minolta AF 35-70mm F4 or Other Lens"),
        (2552, "Minolta AF 28-85mm F3.5-4.5 or Other Lens"),
        (2553, "Minolta AF 28-135mm F4-4.5 or Other Lens"),
        (2554, "Minolta AF 35-105mm F3.5-4.5"),
        (2555, "Minolta AF 70-210mm F4 Macro or Sigma Lens"),
        (2556, "Minolta AF 135mm F2.8"),
        (2557, "Minolta/Sony AF 28mm F2.8"),
        (2558, "Minolta AF 24-50mm F4"),
        (2560, "Minolta AF 100-200mm F4.5"),
        (2561, "Minolta AF 75-300mm F4.5-5.6 or Sigma Lens"),
        (2562, "Minolta AF 50mm F1.4 [New]"),
        (2563, "Minolta AF 300mm F2.8 APO or Sigma Lens"),
        (2564, "Minolta AF 50mm F2.8 Macro or Sigma Lens"),
        (2565, "Minolta AF 600mm F4 APO"),
        (2566, "Minolta AF 24mm F2.8 or Sigma Lens"),
        (2572, "Minolta/Sony AF 500mm F8 Reflex"),
        (2578, "Minolta/Sony AF 16mm F2.8 Fisheye or Sigma Lens"),
        (2579, "Minolta/Sony AF 20mm F2.8 or Tokina Lens"),
        (2581, "Minolta AF 100mm F2.8 Macro [New] or Sigma or Tamron Lens"),
        (2585, "Minolta AF 35-105mm F3.5-4.5 New or Tamron Lens"),
        (2588, "Minolta AF 70-210mm F3.5-4.5"),
        (2589, "Minolta AF 80-200mm F2.8 APO or Tokina Lens"),
        (2590, "Minolta AF 200mm F2.8 G APO + Minolta AF 1.4x APO or Other Lens + 1.4x"),
        (2591, "Minolta AF 35mm F1.4"),
        (2592, "Minolta AF 85mm F1.4 G (D)"),
        (2593, "Minolta AF 200mm F2.8 APO"),
        (2594, "Minolta AF 3x-1x F1.7-2.8 Macro"),
        (2596, "Minolta AF 28mm F2"),
        (2597, "Minolta AF 35mm F2 [New]"),
        (2598, "Minolta AF 100mm F2"),
        (2601, "Minolta AF 200mm F2.8 G APO + Minolta AF 2x APO or Other Lens + 2x"),
        (2604, "Minolta AF 80-200mm F4.5-5.6"),
        (2605, "Minolta AF 35-80mm F4-5.6"),
        (2606, "Minolta AF 100-300mm F4.5-5.6"),
        (2607, "Minolta AF 35-80mm F4-5.6"),
        (2608, "Minolta AF 300mm F2.8 HS-APO G"),
        (2609, "Minolta AF 600mm F4 HS-APO G"),
        (2612, "Minolta AF 200mm F2.8 HS-APO G"),
        (2613, "Minolta AF 50mm F1.7 New"),
        (2615, "Minolta AF 28-105mm F3.5-4.5 xi"),
        (2616, "Minolta AF 35-200mm F4.5-5.6 xi"),
        (2618, "Minolta AF 28-80mm F4-5.6 xi"),
        (2619, "Minolta AF 80-200mm F4.5-5.6 xi"),
        (2620, "Minolta AF 28-70mm F2.8 G"),
        (2621, "Minolta AF 100-300mm F4.5-5.6 xi"),
        (2624, "Minolta AF 35-80mm F4-5.6 Power Zoom"),
        (2628, "Minolta AF 80-200mm F2.8 HS-APO G"),
        (2629, "Minolta AF 85mm F1.4 New"),
        (2631, "Minolta AF 100-300mm F4.5-5.6 APO"),
        (2632, "Minolta AF 24-50mm F4 New"),
        (2638, "Minolta AF 50mm F2.8 Macro New"),
        (2639, "Minolta AF 100mm F2.8 Macro"),
        (2641, "Minolta/Sony AF 20mm F2.8 New"),
        (2642, "Minolta AF 24mm F2.8 New"),
        (2644, "Minolta AF 100-400mm F4.5-6.7 APO"),
        (2662, "Minolta AF 50mm F1.4 New"),
        (2667, "Minolta AF 35mm F2 New"),
        (2668, "Minolta AF 28mm F2 New"),
        (2672, "Minolta AF 24-105mm F3.5-4.5 (D)"),
        (3046, "Metabones Canon EF Speed Booster"),
        (4567, "Tokina 70-210mm F4-5.6"),
        (4568, "Tokina AF 35-200mm F4-5.6 Zoom SD"),
        (4570, "Tamron AF 35-135mm F3.5-4.5"),
        (4571, "Vivitar 70-210mm F4.5-5.6"),
        (4574, "2x Teleconverter or Tamron or Tokina Lens"),
        (4575, "1.4x Teleconverter"),
        (4585, "Tamron SP AF 300mm F2.8 LD IF"),
        (4586, "Tamron SP AF 35-105mm F2.8 LD Aspherical IF"),
        (4587, "Tamron AF 70-210mm F2.8 SP LD"),
        (4812, "Metabones Canon EF Speed Booster Ultra"),
        (6118, "Canon EF Adapter"),
        (6528, "Sigma 16mm F2.8 Filtermatic Fisheye"),
        (6553, "E-Mount, T-Mount, Other Lens or no lens"),
        (18688, "Sigma MC-11 SA-E Mount Converter with not-supported Sigma lens"),
        (25501, "Minolta AF 50mm F1.7"),
        (25511, "Minolta AF 35-70mm F4 or Other Lens"),
        (25521, "Minolta AF 28-85mm F3.5-4.5 or Other Lens"),
        (25531, "Minolta AF 28-135mm F4-4.5 or Other Lens"),
        (25541, "Minolta AF 35-105mm F3.5-4.5"),
        (25551, "Minolta AF 70-210mm F4 Macro or Sigma Lens"),
        (25561, "Minolta AF 135mm F2.8"),
        (25571, "Minolta/Sony AF 28mm F2.8"),
        (25581, "Minolta AF 24-50mm F4"),
        (25601, "Minolta AF 100-200mm F4.5"),
        (25611, "Minolta AF 75-300mm F4.5-5.6 or Sigma Lens"),
        (25621, "Minolta AF 50mm F1.4 [New]"),
        (25631, "Minolta AF 300mm F2.8 APO or Sigma Lens"),
        (25641, "Minolta AF 50mm F2.8 Macro or Sigma Lens"),
        (25651, "Minolta AF 600mm F4 APO"),
        (25661, "Minolta AF 24mm F2.8 or Sigma Lens"),
        (25721, "Minolta/Sony AF 500mm F8 Reflex"),
        (25781, "Minolta/Sony AF 16mm F2.8 Fisheye or Sigma Lens"),
        (25791, "Minolta/Sony AF 20mm F2.8 or Tokina Lens"),
        (25811, "Minolta AF 100mm F2.8 Macro [New] or Sigma or Tamron Lens"),
        (25851, "Beroflex 35-135mm F3.5-4.5"),
        (25858, "Minolta AF 35-105mm F3.5-4.5 New or Tamron Lens"),
        (25881, "Minolta AF 70-210mm F3.5-4.5"),
        (25891, "Minolta AF 80-200mm F2.8 APO or Tokina Lens"),
        (25901, "Minolta AF 200mm F2.8 G APO + Minolta AF 1.4x APO or Other Lens + 1.4x"),
        (25911, "Minolta AF 35mm F1.4"),
        (25921, "Minolta AF 85mm F1.4 G (D)"),
        (25931, "Minolta AF 200mm F2.8 APO"),
        (25941, "Minolta AF 3x-1x F1.7-2.8 Macro"),
        (25961, "Minolta AF 28mm F2"),
        (25971, "Minolta AF 35mm F2 [New]"),
        (25981, "Minolta AF 100mm F2"),
        (26011, "Minolta AF 200mm F2.8 G APO + Minolta AF 2x APO or Other Lens + 2x"),
        (26041, "Minolta AF 80-200mm F4.5-5.6"),
        (26051, "Minolta AF 35-80mm F4-5.6"),
        (26061, "Minolta AF 100-300mm F4.5-5.6"),
        (26071, "Minolta AF 35-80mm F4-5.6"),
        (26081, "Minolta AF 300mm F2.8 HS-APO G"),
        (26091, "Minolta AF 600mm F4 HS-APO G"),
        (26121, "Minolta AF 200mm F2.8 HS-APO G"),
        (26131, "Minolta AF 50mm F1.7 New"),
        (26151, "Minolta AF 28-105mm F3.5-4.5 xi"),
        (26161, "Minolta AF 35-200mm F4.5-5.6 xi"),
        (26181, "Minolta AF 28-80mm F4-5.6 xi"),
        (26191, "Minolta AF 80-200mm F4.5-5.6 xi"),
        (26201, "Minolta AF 28-70mm F2.8 G"),
        (26211, "Minolta AF 100-300mm F4.5-5.6 xi"),
        (26241, "Minolta AF 35-80mm F4-5.6 Power Zoom"),
        (26281, "Minolta AF 80-200mm F2.8 HS-APO G"),
        (26291, "Minolta AF 85mm F1.4 New"),
        (26311, "Minolta AF 100-300mm F4.5-5.6 APO"),
        (26321, "Minolta AF 24-50mm F4 New"),
        (26381, "Minolta AF 50mm F2.8 Macro New"),
        (26391, "Minolta AF 100mm F2.8 Macro"),
        (26411, "Minolta/Sony AF 20mm F2.8 New"),
        (26421, "Minolta AF 24mm F2.8 New"),
        (26441, "Minolta AF 100-400mm F4.5-6.7 APO"),
        (26621, "Minolta AF 50mm F1.4 New"),
        (26671, "Minolta AF 35mm F2 New"),
        (26681, "Minolta AF 28mm F2 New"),
        (26721, "Minolta AF 24-105mm F3.5-4.5 (D)"),
        (30464, "Metabones Canon EF Speed Booster"),
        (45671, "Tokina 70-210mm F4-5.6"),
        (45681, "Tokina AF 35-200mm F4-5.6 Zoom SD"),
        (45701, "Tamron AF 35-135mm F3.5-4.5"),
        (45711, "Vivitar 70-210mm F4.5-5.6"),
        (45741, "2x Teleconverter or Tamron or Tokina Lens"),
        (45751, "1.4x Teleconverter"),
        (45851, "Tamron SP AF 300mm F2.8 LD IF"),
        (45861, "Tamron SP AF 35-105mm F2.8 LD Aspherical IF"),
        (45871, "Tamron AF 70-210mm F2.8 SP LD"),
        (48128, "Metabones Canon EF Speed Booster Ultra"),
        (61184, "Canon EF Adapter"),
        (65280, "Sigma 16mm F2.8 Filtermatic Fisheye"),
        (65535, "E-Mount, T-Mount, Other Lens or no lens"),
    ],
    texts: &[
        ("128.1", "Tamron AF 18-200mm F3.5-6.3 XR Di II LD Aspherical [IF] Macro"),
        ("128.10", "Sigma 85mm F1.4 EX DG HSM"),
        ("128.11", "Sigma 24-70mm F2.8 IF EX DG HSM"),
        ("128.12", "Sigma 18-250mm F3.5-6.3 DC OS HSM"),
        ("128.13", "Sigma 17-50mm F2.8 EX DC HSM"),
        ("128.14", "Sigma 17-70mm F2.8-4 DC Macro HSM"),
        ("128.15", "Sigma 150mm F2.8 EX DG OS HSM APO Macro"),
        ("128.16", "Sigma 150-500mm F5-6.3 APO DG OS HSM"),
        ("128.17", "Tamron AF 28-105mm F4-5.6 [IF]"),
        ("128.18", "Sigma 35mm F1.4 DG HSM"),
        ("128.19", "Sigma 18-35mm F1.8 DC HSM"),
        ("128.2", "Tamron AF 28-300mm F3.5-6.3 XR Di LD Aspherical [IF] Macro"),
        ("128.20", "Sigma 50-500mm F4.5-6.3 APO DG OS HSM"),
        ("128.21", "Sigma 24-105mm F4 DG HSM | A"),
        ("128.22", "Sigma 30mm F1.4"),
        ("128.23", "Sigma 35mm F1.4 DG HSM | A"),
        ("128.24", "Sigma 105mm F2.8 EX DG OS HSM Macro"),
        ("128.25", "Sigma 180mm F2.8 EX DG OS HSM APO Macro"),
        ("128.26", "Sigma 18-300mm F3.5-6.3 DC Macro HSM | C"),
        ("128.27", "Sigma 18-50mm F2.8-4.5 DC HSM"),
        ("128.3", "Tamron AF 28-200mm F3.8-5.6 XR Di Aspherical [IF] Macro"),
        ("128.4", "Tamron SP AF 17-35mm F2.8-4 Di LD Aspherical IF"),
        ("128.5", "Sigma AF 50-150mm F2.8 EX DC APO HSM II"),
        ("128.6", "Sigma 10-20mm F3.5 EX DC HSM"),
        ("128.7", "Sigma 70-200mm F2.8 II EX DG APO MACRO HSM"),
        ("128.8", "Sigma 10mm F2.8 EX DC HSM Fisheye"),
        ("128.9", "Sigma 50mm F1.4 EX DG HSM"),
        ("129.1", "Tamron 200-400mm F5.6 LD"),
        ("129.2", "Tamron 70-300mm F4-5.6 LD"),
        ("24.1", "Sigma 18-50mm F2.8"),
        ("24.2", "Sigma 17-70mm F2.8-4.5 DC Macro"),
        ("24.3", "Sigma 20-40mm F2.8 EX DG Aspherical IF"),
        ("24.4", "Sigma 18-200mm F3.5-6.3 DC"),
        ("24.5", "Sigma DC 18-125mm F4-5,6 D"),
        ("24.6", "Tamron SP AF 28-75mm F2.8 XR Di LD Aspherical [IF] Macro"),
        ("24.7", "Sigma 15-30mm F3.5-4.5 EX DG Aspherical"),
        ("25.1", "Sigma 100-300mm F4 EX (APO (D) or D IF)"),
        ("25.2", "Sigma 70mm F2.8 EX DG Macro"),
        ("25.3", "Sigma 20mm F1.8 EX DG Aspherical RF"),
        ("25.4", "Sigma 30mm F1.4 EX DC"),
        ("25.5", "Sigma 24mm F1.8 EX DG ASP Macro"),
        ("255.1", "Tamron SP AF 17-50mm F2.8 XR Di II LD Aspherical"),
        ("255.2", "Tamron AF 18-250mm F3.5-6.3 XR Di II LD"),
        ("255.3", "Tamron AF 55-200mm F4-5.6 Di II LD Macro"),
        ("255.4", "Tamron AF 70-300mm F4-5.6 Di LD Macro 1:2"),
        ("255.5", "Tamron SP AF 200-500mm F5.0-6.3 Di LD IF"),
        ("255.6", "Tamron SP AF 10-24mm F3.5-4.5 Di II LD Aspherical IF"),
        ("255.7", "Tamron SP AF 70-200mm F2.8 Di LD IF Macro"),
        ("255.8", "Tamron SP AF 28-75mm F2.8 XR Di LD Aspherical IF"),
        ("255.9", "Tamron AF 90-300mm F4.5-5.6 Telemacro"),
        ("2551.1", "Sigma UC AF 28-70mm F3.5-4.5"),
        ("2551.2", "Sigma AF 28-70mm F2.8"),
        ("2551.3", "Sigma M-AF 70-200mm F2.8 EX Aspherical"),
        ("2551.4", "Quantaray M-AF 35-80mm F4-5.6"),
        ("2551.5", "Tokina 28-70mm F2.8-4.5 AF"),
        ("25511.1", "Sigma UC AF 28-70mm F3.5-4.5"),
        ("25511.2", "Sigma AF 28-70mm F2.8"),
        ("25511.3", "Sigma M-AF 70-200mm F2.8 EX Aspherical"),
        ("25511.4", "Quantaray M-AF 35-80mm F4-5.6"),
        ("25511.5", "Tokina 28-70mm F2.8-4.5 AF"),
        ("2552.1", "Tokina 19-35mm F3.5-4.5"),
        ("2552.2", "Tokina 28-70mm F2.8 AT-X"),
        ("2552.3", "Tokina 80-400mm F4.5-5.6 AT-X AF II 840"),
        ("2552.4", "Tokina AF PRO 28-80mm F2.8 AT-X 280"),
        ("2552.5", "Tokina AT-X PRO [II] AF 28-70mm F2.6-2.8 270"),
        ("2552.6", "Tamron AF 19-35mm F3.5-4.5"),
        ("2552.7", "Angenieux AF 28-70mm F2.6"),
        ("2552.8", "Tokina AT-X 17 AF 17mm F3.5"),
        ("2552.9", "Tokina 20-35mm F3.5-4.5 II AF"),
        ("25521.1", "Tokina 19-35mm F3.5-4.5"),
        ("25521.2", "Tokina 28-70mm F2.8 AT-X"),
        ("25521.3", "Tokina 80-400mm F4.5-5.6 AT-X AF II 840"),
        ("25521.4", "Tokina AF PRO 28-80mm F2.8 AT-X 280"),
        ("25521.5", "Tokina AT-X PRO [II] AF 28-70mm F2.6-2.8 270"),
        ("25521.6", "Tamron AF 19-35mm F3.5-4.5"),
        ("25521.7", "Angenieux AF 28-70mm F2.6"),
        ("25521.8", "Tokina AT-X 17 AF 17mm F3.5"),
        ("25521.9", "Tokina 20-35mm F3.5-4.5 II AF"),
        ("2553.1", "Sigma ZOOM-alpha 35-135mm F3.5-4.5"),
        ("2553.2", "Sigma 28-105mm F2.8-4 Aspherical"),
        ("2553.3", "Sigma 28-105mm F4-5.6 UC"),
        ("2553.4", "Tokina AT-X 242 AF 24-200mm F3.5-5.6"),
        ("25531.1", "Sigma ZOOM-alpha 35-135mm F3.5-4.5"),
        ("25531.2", "Sigma 28-105mm F2.8-4 Aspherical"),
        ("25531.3", "Sigma 28-105mm F4-5.6 UC"),
        ("25531.4", "Tokina AT-X 242 AF 24-200mm F3.5-5.6"),
        ("2555.1", "Sigma 70-210mm F4-5.6 APO"),
        ("2555.2", "Sigma M-AF 70-200mm F2.8 EX APO"),
        ("2555.3", "Sigma 75-200mm F2.8-3.5"),
        ("25551.1", "Sigma 70-210mm F4-5.6 APO"),
        ("25551.2", "Sigma M-AF 70-200mm F2.8 EX APO"),
        ("25551.3", "Sigma 75-200mm F2.8-3.5"),
        ("2561.1", "Sigma 70-300mm F4-5.6 DL Macro"),
        ("2561.10", "Sigma 1000mm F8 APO"),
        ("2561.2", "Sigma 300mm F4 APO Macro"),
        ("2561.3", "Sigma AF 500mm F4.5 APO"),
        ("2561.4", "Sigma AF 170-500mm F5-6.3 APO Aspherical"),
        ("2561.5", "Tokina AT-X AF 300mm F4"),
        ("2561.6", "Tokina AT-X AF 400mm F5.6 SD"),
        ("2561.7", "Tokina AF 730 II 75-300mm F4.5-5.6"),
        ("2561.8", "Sigma 800mm F5.6 APO"),
        ("2561.9", "Sigma AF 400mm F5.6 APO Macro"),
        ("25611.1", "Sigma 70-300mm F4-5.6 DL Macro"),
        ("25611.10", "Sigma 1000mm F8 APO"),
        ("25611.2", "Sigma 300mm F4 APO Macro"),
        ("25611.3", "Sigma AF 500mm F4.5 APO"),
        ("25611.4", "Sigma AF 170-500mm F5-6.3 APO Aspherical"),
        ("25611.5", "Tokina AT-X AF 300mm F4"),
        ("25611.6", "Tokina AT-X AF 400mm F5.6 SD"),
        ("25611.7", "Tokina AF 730 II 75-300mm F4.5-5.6"),
        ("25611.8", "Sigma 800mm F5.6 APO"),
        ("25611.9", "Sigma AF 400mm F5.6 APO Macro"),
        ("2563.1", "Sigma AF 50-500mm F4-6.3 EX DG APO"),
        ("2563.2", "Sigma AF 170-500mm F5-6.3 APO Aspherical"),
        ("2563.3", "Sigma AF 500mm F4.5 EX DG APO"),
        ("2563.4", "Sigma 400mm F5.6 APO"),
        ("25631.1", "Sigma AF 50-500mm F4-6.3 EX DG APO"),
        ("25631.2", "Sigma AF 170-500mm F5-6.3 APO Aspherical"),
        ("25631.3", "Sigma AF 500mm F4.5 EX DG APO"),
        ("25631.4", "Sigma 400mm F5.6 APO"),
        ("2564.1", "Sigma 50mm F2.8 EX Macro"),
        ("25641.1", "Sigma 50mm F2.8 EX Macro"),
        ("2566.1", "Sigma 17-35mm F2.8-4 EX Aspherical"),
        ("25661.1", "Sigma 17-35mm F2.8-4 EX Aspherical"),
        ("2578.1", "Sigma 8mm F4 EX [DG] Fisheye"),
        ("2578.2", "Sigma 14mm F3.5"),
        ("2578.3", "Sigma 15mm F2.8 Fisheye"),
        ("25781.1", "Sigma 8mm F4 EX [DG] Fisheye"),
        ("25781.2", "Sigma 14mm F3.5"),
        ("25781.3", "Sigma 15mm F2.8 Fisheye"),
        ("2579.1", "Tokina AT-X Pro DX 11-16mm F2.8"),
        ("25791.1", "Tokina AT-X Pro DX 11-16mm F2.8"),
        ("2581.1", "Sigma AF 90mm F2.8 Macro"),
        ("2581.2", "Sigma AF 105mm F2.8 EX [DG] Macro"),
        ("2581.3", "Sigma 180mm F5.6 Macro"),
        ("2581.4", "Sigma 180mm F3.5 EX DG Macro"),
        ("2581.5", "Tamron 90mm F2.8 Macro"),
        ("25811.1", "Sigma AF 90mm F2.8 Macro"),
        ("25811.2", "Sigma AF 105mm F2.8 EX [DG] Macro"),
        ("25811.3", "Sigma 180mm F5.6 Macro"),
        ("25811.4", "Sigma 180mm F3.5 EX DG Macro"),
        ("25811.5", "Tamron 90mm F2.8 Macro"),
        ("2585.1", "Beroflex 35-135mm F3.5-4.5"),
        ("2585.2", "Tamron 24-135mm F3.5-5.6"),
        ("25858.1", "Tamron 24-135mm F3.5-5.6"),
        ("2589.1", "Tokina 80-200mm F2.8"),
        ("25891.1", "Tokina 80-200mm F2.8"),
        ("2590.1", "Minolta AF 600mm F4 HS-APO G + Minolta AF 1.4x APO"),
        ("25901.1", "Minolta AF 600mm F4 HS-APO G + Minolta AF 1.4x APO"),
        ("2601.1", "Minolta AF 600mm F4 HS-APO G + Minolta AF 2x APO"),
        ("26011.1", "Minolta AF 600mm F4 HS-APO G + Minolta AF 2x APO"),
        ("28.1", "Tamron SP AF 90mm F2.8 Di Macro"),
        ("28.2", "Tamron SP AF 180mm F3.5 Di LD [IF] Macro"),
        ("30.1", "Sigma AF 10-20mm F4-5.6 EX DC"),
        ("30.2", "Sigma AF 12-24mm F4.5-5.6 EX DG"),
        ("30.3", "Sigma 28-70mm EX DG F2.8"),
        ("30.4", "Sigma 55-200mm F4-5.6 DC"),
        ("31.1", "Minolta/Sony AF 50mm F3.5 Macro"),
        ("41.1", "Tamron SP AF 11-18mm F4.5-5.6 Di II LD Aspherical IF"),
        ("4574.1", "Tamron SP AF 90mm F2.5"),
        ("4574.2", "Tokina RF 500mm F8.0 x2"),
        ("4574.3", "Tokina 300mm F2.8 x2"),
        ("45741.1", "Tamron SP AF 90mm F2.5"),
        ("45741.2", "Tokina RF 500mm F8.0 x2"),
        ("45741.3", "Tokina 300mm F2.8 x2"),
        ("48.1", "Carl Zeiss Vario-Sonnar T* 24-70mm F2.8 ZA SSM II (SAL2470Z2)"),
        ("48.2", "Tamron SP 24-70mm F2.8 Di USD"),
        ("52.1", "Sony 70-300mm F4.5-5.6 G SSM II (SAL70300G2)"),
        ("52.2", "Tamron SP 70-300mm F4-5.6 Di USD"),
        ("54.1", "Carl Zeiss Vario-Sonnar T* 16-35mm F2.8 ZA SSM II (SAL1635Z2)"),
        ("55.1", "Sony DT 18-55mm F3.5-5.6 SAM II (SAL18552)"),
        ("57.1", "Tamron SP AF 60mm F2 Di II LD [IF] Macro 1:1"),
        ("57.2", "Tamron 18-270mm F3.5-6.3 Di II PZD"),
        ("6553.1", "Arax MC 35mm F2.8 Tilt+Shift"),
        ("6553.2", "Arax MC 80mm F2.8 Tilt+Shift"),
        ("6553.3", "Zenitar MF 16mm F2.8 Fisheye M42"),
        ("6553.4", "Samyang 500mm Mirror F8.0"),
        ("6553.5", "Pentacon Auto 135mm F2.8"),
        ("6553.6", "Pentacon Auto 29mm F2.8"),
        ("6553.7", "Helios 44-2 58mm F2.0"),
        ("65535.1", "Arax MC 35mm F2.8 Tilt+Shift"),
        ("65535.2", "Arax MC 80mm F2.8 Tilt+Shift"),
        ("65535.3", "Zenitar MF 16mm F2.8 Fisheye M42"),
        ("65535.4", "Samyang 500mm Mirror F8.0"),
        ("65535.5", "Pentacon Auto 135mm F2.8"),
        ("65535.6", "Pentacon Auto 29mm F2.8"),
        ("65535.7", "Helios 44-2 58mm F2.0"),
        ("7.1", "Minolta AF 100-400mm F4.5-6.7 APO"),
        ("7.2", "Sigma AF 100-300mm F4 EX DG IF"),
    ],
    other: Some(minolta::lens_with_adapter),
    ..Lookup::EMPTY
};

pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        choice(id(0x0010), &[
            info("CameraInfo", &[
                DataCondition(|cx| cx.count == 368 || cx.count == 5478),
                SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&CAMERA_INFO) }),
            ]),
            info("CameraInfo2", &[
                DataCondition(|cx| cx.count == 5506 || cx.count == 6118),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&CAMERA_INFO2) }),
            ]),
            info("CameraInfo3", &[
                DataCondition(|cx| cx.count == 15360),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&CAMERA_INFO3) }),
            ]),
            info("CameraInfoUnknown", &[SubTable(&CAMERA_INFO_UNKNOWN)]),
        ]),
        choice(id(0x0020), &[
            info("FocusInfo", &[
                DataCondition(|cx| cx.count == 19154 || cx.count == 19148),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&FOCUS_INFO) }),
            ]),
            info("MoreInfo", &[SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&MORE_INFO) })]),
        ]),
        tag(0x0102, "Quality", &[
            Writable("int32u"),
            PrintMap(&[
                (0, "RAW"),
                (1, "Super Fine"),
                (2, "Fine"),
                (3, "Standard"),
                (4, "Economy"),
                (5, "Extra Fine"),
                (6, "RAW + JPEG/HEIF"),
                (7, "Compressed RAW"),
                (8, "Compressed RAW + JPEG"),
                (9, "Light"),
                (4294967295, "n/a"),
            ]),
        ]),
        tag(0x0104, "FlashExposureComp", &[Description("Flash Exposure Compensation"), Writable("rational64s")]),
        tag(0x0105, "Teleconverter", &[Writable("int32u"), PrintHex, PrintMap(minolta::MINOLTA_TELECONVERTERS)]),
        tag(0x0112, "WhiteBalanceFineTune", &[Format("int32s"), Writable("int32u")]),
        choice(id(0x0114), &[
            info("CameraSettings", &[
                DataCondition(|cx| cx.count == 280 || cx.count == 364),
                SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&CAMERA_SETTINGS) }),
            ]),
            info("CameraSettings2", &[
                DataCondition(|cx| cx.count == 332),
                SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&CAMERA_SETTINGS2) }),
            ]),
            info("CameraSettings3", &[
                DataCondition(|cx| cx.count == 1536 || cx.count == 2048),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&CAMERA_SETTINGS3) }),
            ]),
            info("CameraSettingsUnknown", &[SubDirectory(&SubDir {
                byte_order: "BigEndian",
                ..SubDir::of(&CAMERA_SETTINGS_UNKNOWN)
            })]),
        ]),
        tag(0x0115, "WhiteBalance", &[
            Priority(2),
            Writable("int32u"),
            PrintHex,
            PrintMap(&[
                (0, "Auto"),
                (1, "Color Temperature/Color Filter"),
                (0x10, "Daylight"),
                (0x20, "Cloudy"),
                (0x30, "Shade"),
                (0x40, "Tungsten"),
                (0x50, "Flash"),
                (0x60, "Fluorescent"),
                (0x70, "Custom"),
                (0x80, "Underwater"),
            ]),
        ]),
        choice(id(0x0116), &[
            info("ExtraInfo", &[
                Condition(|cx| re!(r"^DSLR-A(850|900)\b").is_match(cx.model())),
                SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&EXTRA_INFO) }),
            ]),
            info("ExtraInfo2", &[
                Condition(|cx| re!(r"^DSLR-A(230|290|330|380|390)\b").is_match(cx.model())),
                SubTable(&EXTRA_INFO2),
            ]),
            info("ExtraInfo3", &[SubTable(&EXTRA_INFO3)]),
        ]),
        tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), SubTable(&print_im::MAIN)]),
        tag(0x1000, "MultiBurstMode", &[
            DataCondition(|cx| cx.format == "undef"),
            Format("int8u"),
            Writable("undef"),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x1001, "MultiBurstImageWidth", &[DataCondition(|cx| cx.format == "int16u"), Writable("int16u")]),
        tag(0x1002, "MultiBurstImageHeight", &[DataCondition(|cx| cx.format == "int16u"), Writable("int16u")]),
        tag(0x1003, "Panorama", &[
            DataCondition(|cx| {
                cx.set("Panorama", Value::bool(re!(r"^(\x00\x00)?\x01\x01").is_match(cx.data)));
                cx.get("Panorama").truthy()
            }),
            SubTable(&PANORAMA),
        ]),
        tag(0x2001, "PreviewImage", &[
            Group2("Preview"),
            Writable("undef"),
            DataTag("PreviewImage"),
            WriteCheck(|v, _| unless(re!(r"(?s)^(none|.{32}\xff\xd8\xff)").is_match(v), "Not a valid image")),
            RawConv(|v, cx| {
                let mut v = v.clone();
                if v.starts_with("Binary") {
                    return binary(&v);
                }
                if v.len() > 0x20 {
                    v = v.substr_from(0x20);
                }
                if let Some(v) = re!(r"(?s)^.(\xd8\xff[\xdb\xe1])").changed(&v, b"\xff\x24\x31") {
                    return binary(v);
                }
                if !(v == "none" || v == "") {
                    cx.set("PreviewError", 1);
                }
                Undef
            }),
            ValueConvInv(preview_image_inv),
        ]),
        tag(0x2002, "Rating", &[Writable("int32u")]),
        tag(0x2004, "Contrast", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2005, "Saturation", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2006, "Sharpness", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2007, "Brightness", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2008, "LongExposureNoiseReduction", &[
            Writable("int32u"),
            PrintHex,
            PrintMap(&[
                (0, "Off"),
                (1, "On (unused)"),
                (0x10001, "On (dark subtracted)"),
                (0xffff0000, "Off (65535)"),
                (0xffff0001, "On (65535)"),
                (0xffffffff, "n/a"),
            ]),
        ]),
        tag(0x2009, "HighISONoiseReduction", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Normal"), (3, "High"), (256, "Auto"), (65535, "n/a")]),
        ]),
        tag(0x200a, "HDR", &[
            Format("int16u"),
            Count(2),
            Writable("int32u"),
            PrintHex,
            PrintConvs(&[
                Conv::Map(&[
                    (0, "Off"),
                    (1, "Auto"),
                    (0x10, "1.0 EV"),
                    (0x11, "1.5 EV"),
                    (0x12, "2.0 EV"),
                    (0x13, "2.5 EV"),
                    (0x14, "3.0 EV"),
                    (0x15, "3.5 EV"),
                    (0x16, "4.0 EV"),
                    (0x17, "4.5 EV"),
                    (0x18, "5.0 EV"),
                    (0x19, "5.5 EV"),
                    (0x1a, "6.0 EV"),
                ]),
                Conv::Map(&[
                    (0, "Uncorrected image"),
                    (1, "HDR image (good)"),
                    (2, "HDR image (fail 1)"),
                    (3, "HDR image (fail 2)"),
                ]),
            ]),
        ]),
        tag(0x200b, "MultiFrameNoiseReduction", &[
            Writable("int32u"),
            PrintMap(&[(0, "Off"), (1, "On"), (255, "n/a")]),
        ]),
        tag(0x200e, "PictureEffect", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Toy Camera"),
                (2, "Pop Color"),
                (3, "Posterization"),
                (4, "Posterization B/W"),
                (5, "Retro Photo"),
                (6, "Soft High Key"),
                (7, "Partial Color (red)"),
                (8, "Partial Color (green)"),
                (9, "Partial Color (blue)"),
                (10, "Partial Color (yellow)"),
                (13, "High Contrast Monochrome"),
                (16, "Toy Camera (normal)"),
                (17, "Toy Camera (cool)"),
                (18, "Toy Camera (warm)"),
                (19, "Toy Camera (green)"),
                (20, "Toy Camera (magenta)"),
                (32, "Soft Focus (low)"),
                (33, "Soft Focus"),
                (34, "Soft Focus (high)"),
                (48, "Miniature (auto)"),
                (49, "Miniature (top)"),
                (50, "Miniature (middle horizontal)"),
                (51, "Miniature (bottom)"),
                (52, "Miniature (left)"),
                (53, "Miniature (middle vertical)"),
                (54, "Miniature (right)"),
                (64, "HDR Painting (low)"),
                (65, "HDR Painting"),
                (66, "HDR Painting (high)"),
                (80, "Rich-tone Monochrome"),
                (97, "Water Color"),
                (98, "Water Color 2"),
                (112, "Illustration (low)"),
                (113, "Illustration"),
                (114, "Illustration (high)"),
            ]),
        ]),
        tag(0x200f, "SoftSkinEffect", &[
            Writable("int32u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Mid"), (3, "High"), (4294967295, "n/a")]),
        ]),
        choice(id(0x2010), &[
            info("Tag2010a", &[Condition(|cx| re!("^NEX-5N$").is_match(cx.model())), SubTable(&TAG2010A)]),
            info("Tag2010b", &[
                Condition(|cx| re!("^(SLT-A(65|77)V?|NEX-(7|VG20E)|Lunar)$").is_match(cx.model())),
                SubTable(&TAG2010B),
            ]),
            info("Tag2010c", &[
                Condition(|cx| re!("^(SLT-A(37|57)|NEX-F3)$").is_match(cx.model())),
                SubTable(&TAG2010C),
            ]),
            info("Tag2010d", &[
                Condition(|cx| {
                    re!("^(DSC-(HX10V|HX20V|HX30V|HX200V|TX66|TX200V|TX300V|WX50|WX70|WX100|WX150))$").is_match(cx.model())
                        && !cx.get("Panorama").truthy()
                }),
                SubTable(&TAG2010D),
            ]),
            info("Tag2010e", &[
                Condition(|cx| {
                    re!(concat!(
                        "^(SLT-A99V?|HV|SLT-A58|ILCE-(3000|3500)|NEX-(3N|5R|5T|6|VG900|VG30E)|DSC-(RX100|RX1|",
                        "RX1R)|Stellar)$",
                    )).is_match(cx.model())
                        || re!("^(DSC-(HX300|HX50|HX50V|TX30|WX60|WX80|WX200|WX300))$").is_match(cx.model())
                            && !cx.get("Panorama").truthy()
                }),
                SubTable(&TAG2010E),
            ]),
            info("Tag2010f", &[
                Condition(|cx| re!("^(DSC-(RX100M2|QX10|QX100))$").is_match(cx.model())),
                SubTable(&TAG2010F),
            ]),
            info("Tag2010g", &[
                Condition(|cx| {
                    re!(concat!(
                        "^(DSC-(QX30|RX10|RX100M3|HX60V|HX350|HX400V|WX220|WX350)|ILCE-(7(R|S|M2)?|[56]000|",
                        r"5100|QX1)|ILCA-(68|77M2))\b",
                    )).is_match(cx.model())
                }),
                SubTable(&TAG2010G),
            ]),
            info("Tag2010h", &[
                Condition(|cx| {
                    re!(concat!(
                        "^(DSC-(RX0|RX1RM2|RX10M2|RX10M3|RX100M4|RX100M5|HX80|HX90V?|WX500)|ILCE-(6300|6500|",
                        r"7RM2|7SM2)|ILCA-99M2)\b",
                    )).is_match(cx.model())
                }),
                SubTable(&TAG2010H),
            ]),
            info("Tag2010i", &[
                Condition(|cx| {
                    re!(concat!(
                        "^(ILCE-(6100A?|6400A?|6600|7C|7M3|7RM3A?|7RM4A?|9|9M2)|DSC-(RX10M4|RX100M6|RX100M5A|",
                        r"RX100M7A?|HX95|HX99|RX0M2)|ZV-(1[AF]?|1M2|E10))\b",
                    )).is_match(cx.model())
                }),
                SubTable(&TAG2010I),
            ]),
            info("Tag_0x2010", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        tag(0x2011, "VignettingCorrection", &[
            Writable("int32u"),
            PrintMap(&[(0, "Off"), (2, "Auto"), (4294967295, "n/a")]),
        ]),
        tag(0x2012, "LateralChromaticAberration", &[
            Writable("int32u"),
            PrintMap(&[(0, "Off"), (2, "Auto"), (4294967295, "n/a")]),
        ]),
        tag(0x2013, "DistortionCorrectionSetting", &[
            Writable("int32u"),
            PrintMap(&[(0, "Off"), (2, "Auto"), (4294967295, "n/a")]),
        ]),
        tag(0x2014, "WBShiftAB_GM", &[Count(2), Writable("int32s")]),
        tag(0x2016, "AutoPortraitFramed", &[Writable("int16u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x2017, "FlashAction", &[
            Writable("int32u"),
            PrintMap(&[
                (0, "Did not fire"),
                (1, "Flash Fired"),
                (2, "External Flash Fired"),
                (3, "Wireless Controlled Flash Fired"),
            ]),
        ]),
        tag(0x201a, "ElectronicFrontCurtainShutter", &[Writable("int32u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x201b, "FocusMode", &[
            Condition(|cx| {
                !cx.model().starts_with("DSC-")
                    || re!("^DSC-(RX10M4|RX10M5|RX100M6|RX100M7|RX100M5A|HX95|HX99|RX0M2|RX1RM3)").is_match(cx.model())
            }),
            Priority(0),
            Writable("int8u"),
            PrintMap(&[(0, "Manual"), (2, "AF-S"), (3, "AF-C"), (4, "AF-A"), (6, "DMF"), (7, "AF-D")]),
        ]),
        choice(id(0x201c), &[
            info("AFAreaModeSetting", &[
                Condition(|cx| re!("^(SLT-|HV)").is_match(cx.model())),
                Writable("int8u"),
                PrintMap(&[(0, "Wide"), (4, "Local"), (8, "Zone"), (9, "Spot")]),
            ]),
            info("AFAreaModeSetting", &[
                Condition(|cx| {
                    re!("^(NEX-|ILCE-|ILME-|ZV-|DSC-(RX10M4|RX10M5|RX100M6|RX100M7|RX100M5A|HX95|HX99|RX0M2|RX1RM3))").is_match(cx.model())
                }),
                Writable("int8u"),
                DataMember("AFAreaILCE"),
                RawConv(|v, cx| cx.keep("AFAreaILCE", v)),
                PrintMap(&[
                    (0, "Wide"),
                    (1, "Center"),
                    (3, "Flexible Spot"),
                    (4, "Flexible Spot (LA-EA4)"),
                    (9, "Center (LA-EA4)"),
                    (11, "Zone"),
                    (12, "Expanded Flexible Spot"),
                    (13, "Custom AF Area"),
                ]),
            ]),
            info("AFAreaModeSetting", &[
                Condition(|cx| cx.model().starts_with("ILCA-")),
                Writable("int8u"),
                DataMember("AFAreaILCA"),
                RawConv(|v, cx| cx.keep("AFAreaILCA", v)),
                PrintMap(&[
                    (0, "Wide"),
                    (4, "Flexible Spot"),
                    (8, "Zone"),
                    (9, "Center"),
                    (12, "Expanded Flexible Spot"),
                ]),
            ]),
        ]),
        tag(0x201d, "FlexibleSpotPosition", &[
            Condition(|cx| {
                re!("^(NEX-|ILCE-|ILME-|ZV-|DSC-(RX10M4|RX10M5|RX100M6|RX100M7|RX100M5A|HX95|HX99|RX0M2|RX1RM3))").is_match(cx.model())
            }),
            Count(2),
            Writable("int16u"),
        ]),
        choice(id(0x201e), &[
            info("AFPointSelected", &[
                Condition(|cx| {
                    re!("^(SLT-|HV)").is_match(cx.model())
                        || re!("^(ILCE-|ILME-)").is_match(cx.model())
                            && cx.get("AFAreaILCE").is_defined()
                            && cx.get("AFAreaILCE") == 4
                }),
                Writable("int8u"),
                PrintMap(&[
                    (0, "Auto"),
                    (1, "Center"),
                    (2, "Top"),
                    (3, "Upper-right"),
                    (4, "Right"),
                    (5, "Lower-right"),
                    (6, "Bottom"),
                    (7, "Lower-left"),
                    (8, "Left"),
                    (9, "Upper-left"),
                    (10, "Far Right"),
                    (11, "Far Left"),
                    (12, "Upper-middle"),
                    (13, "Near Right"),
                    (14, "Lower-middle"),
                    (15, "Near Left"),
                    (16, "Upper Far Right"),
                    (17, "Lower Far Right"),
                    (18, "Lower Far Left"),
                    (19, "Upper Far Left"),
                ]),
            ]),
            info("AFPointSelected", &[
                Condition(|cx| {
                    re!("^ILCA-(68|77M2)").is_match(cx.model())
                        && cx.get("AFAreaILCA").is_defined()
                        && cx.get("AFAreaILCA") != 8
                }),
                Writable("int8u"),
                ValueConv(|v, _| v - 1),
                ValueConvInv(|v, _| v + 1),
                PrintMap(&[
                    (-1, "Auto"),
                    (0, "A5"),
                    (1, "A6"),
                    (2, "A7"),
                    (3, "B2"),
                    (4, "B3"),
                    (5, "B4"),
                    (6, "B5"),
                    (7, "B6"),
                    (8, "B7"),
                    (9, "B8"),
                    (10, "B9"),
                    (11, "B10"),
                    (12, "C1"),
                    (13, "C2"),
                    (14, "C3"),
                    (15, "C4"),
                    (16, "C5"),
                    (17, "C6"),
                    (18, "C7"),
                    (19, "C8"),
                    (20, "C9"),
                    (21, "C10"),
                    (22, "C11"),
                    (23, "D1"),
                    (24, "D2"),
                    (25, "D3"),
                    (26, "D4"),
                    (27, "D5"),
                    (28, "D6"),
                    (29, "D7"),
                    (30, "D8"),
                    (31, "D9"),
                    (32, "D10"),
                    (33, "D11"),
                    (34, "E1"),
                    (35, "E2"),
                    (36, "E3"),
                    (37, "E4"),
                    (38, "E5"),
                    (39, "E6 (Center)"),
                    (40, "E7"),
                    (41, "E8"),
                    (42, "E9"),
                    (43, "E10"),
                    (44, "E11"),
                    (45, "F1"),
                    (46, "F2"),
                    (47, "F3"),
                    (48, "F4"),
                    (49, "F5"),
                    (50, "F6"),
                    (51, "F7"),
                    (52, "F8"),
                    (53, "F9"),
                    (54, "F10"),
                    (55, "F11"),
                    (56, "G1"),
                    (57, "G2"),
                    (58, "G3"),
                    (59, "G4"),
                    (60, "G5"),
                    (61, "G6"),
                    (62, "G7"),
                    (63, "G8"),
                    (64, "G9"),
                    (65, "G10"),
                    (66, "G11"),
                    (67, "H2"),
                    (68, "H3"),
                    (69, "H4"),
                    (70, "H5"),
                    (71, "H6"),
                    (72, "H7"),
                    (73, "H8"),
                    (74, "H9"),
                    (75, "H10"),
                    (76, "I5"),
                    (77, "I6"),
                    (78, "I7"),
                ]),
            ]),
            info("AFPointSelected", &[
                Condition(|cx| {
                    cx.model().starts_with("ILCA-99M2")
                        && cx.get("AFAreaILCA").is_defined()
                        && cx.get("AFAreaILCA") != 8
                }),
                Writable("int8u"),
                PrintLookup(&Lookup {
                    numbers: &[
                        (0, "Auto"),
                        (93, "A5 (93)"),
                        (94, "A6 (94)"),
                        (95, "A7 (95)"),
                        (106, "B2 (106)"),
                        (107, "B3 (107)"),
                        (108, "B4 (108)"),
                        (110, "B5 (110)"),
                        (111, "B6 (111)"),
                        (112, "B7 (112)"),
                        (114, "B8 (114)"),
                        (115, "B9 (115)"),
                        (116, "B10 (116)"),
                        (122, "C1 (122)"),
                        (123, "C2 (123)"),
                        (124, "C3 (124)"),
                        (125, "C4 (125)"),
                        (127, "C5 (127)"),
                        (128, "C6 (128)"),
                        (129, "C7 (129)"),
                        (131, "C8 (131)"),
                        (132, "C9 (132)"),
                        (133, "C10 (133)"),
                        (134, "C11 (134)"),
                        (139, "D1 (139)"),
                        (140, "D2 (140)"),
                        (141, "D3 (141)"),
                        (142, "D4 (142)"),
                        (144, "D5 (144)"),
                        (145, "D6 (145)"),
                        (146, "D7 (146)"),
                        (148, "D8 (148)"),
                        (149, "D9 (149)"),
                        (150, "D10 (150)"),
                        (151, "D11 (151)"),
                        (156, "E1 (156)"),
                        (157, "E2 (157)"),
                        (158, "E3 (158)"),
                        (159, "E4 (159)"),
                        (161, "E5 (161)"),
                        (162, "E6 (162, Center)"),
                        (163, "E7 (163)"),
                        (165, "E8 (165)"),
                        (166, "E9 (166)"),
                        (167, "E10 (167)"),
                        (168, "E11 (168)"),
                        (173, "F1 (173)"),
                        (174, "F2 (174)"),
                        (175, "F3 (175)"),
                        (176, "F4 (176)"),
                        (178, "F5 (178)"),
                        (179, "F6 (179)"),
                        (180, "F7 (180)"),
                        (182, "F8 (182)"),
                        (183, "F9 (183)"),
                        (184, "F10 (184)"),
                        (185, "F11 (185)"),
                        (190, "G1 (190)"),
                        (191, "G2 (191)"),
                        (192, "G3 (192)"),
                        (193, "G4 (193)"),
                        (195, "G5 (195)"),
                        (196, "G6 (196)"),
                        (197, "G7 (197)"),
                        (199, "G8 (199)"),
                        (200, "G9 (200)"),
                        (201, "G10 (201)"),
                        (202, "G11 (202)"),
                        (208, "H2 (208)"),
                        (209, "H3 (209)"),
                        (210, "H4 (210)"),
                        (212, "H5 (212)"),
                        (213, "H6 (213)"),
                        (214, "H7 (214)"),
                        (216, "H8 (216)"),
                        (217, "H9 (217)"),
                        (218, "H10 (218)"),
                        (229, "I5 (229)"),
                        (230, "I6 (230)"),
                        (231, "I7 (231)"),
                    ],
                    other: Some(|v, _, _| v.clone()),
                    ..Lookup::EMPTY
                }),
            ]),
            info("AFPointSelected", &[
                Condition(|cx| {
                    cx.model().starts_with("ILCA-") && cx.get("AFAreaILCA").is_defined() && cx.get("AFAreaILCA") == 8
                }),
                Writable("int8u"),
                PrintMap(&[
                    (0, "n/a"),
                    (1, "Top Left Zone"),
                    (2, "Top Zone"),
                    (3, "Top Right Zone"),
                    (4, "Left Zone"),
                    (5, "Center Zone"),
                    (6, "Right Zone"),
                    (7, "Bottom Left Zone"),
                    (8, "Bottom Zone"),
                    (9, "Bottom Right Zone"),
                ]),
            ]),
            info("AFPointSelected", &[
                Condition(|cx| re!("^(NEX-|ILCE-|ILME-|ZV-|DSC-RX)").is_match(cx.model())),
                Writable("int8u"),
                PrintMap(&[
                    (0, "n/a"),
                    (1, "Center Zone"),
                    (2, "Top Zone"),
                    (3, "Right Zone"),
                    (4, "Left Zone"),
                    (5, "Bottom Zone"),
                    (6, "Bottom Right Zone"),
                    (7, "Bottom Left Zone"),
                    (8, "Top Left Zone"),
                    (9, "Top Right Zone"),
                ]),
            ]),
        ]),
        choice(id(0x2020), &[
            info("AFPointsUsed", &[
                Condition(|cx| !re!("^(ILCA-|DSC-|ZV-)").is_match(cx.model())),
                BitsPerWord(8),
                BitsTotal(80),
                PrintLookup(&Lookup {
                    numbers: &[(0, "(none)")],
                    bits: Some(&[
                        (0, "Center"),
                        (1, "Top"),
                        (2, "Upper-right"),
                        (3, "Right"),
                        (4, "Lower-right"),
                        (5, "Bottom"),
                        (6, "Lower-left"),
                        (7, "Left"),
                        (8, "Upper-left"),
                        (9, "Far Right"),
                        (10, "Far Left"),
                        (11, "Upper-middle"),
                        (12, "Near Right"),
                        (13, "Lower-middle"),
                        (14, "Near Left"),
                        (15, "Upper Far Right"),
                        (16, "Lower Far Right"),
                        (17, "Lower Far Left"),
                        (18, "Upper Far Left"),
                    ]),
                    ..Lookup::EMPTY
                }),
            ]),
            info("AFPointsUsed", &[
                Condition(|cx| re!("^ILCA-(68|77M2)").is_match(cx.model())),
                BitsPerWord(8),
                BitsTotal(80),
                PrintLookup(&Lookup {
                    numbers: &[(0, "(none)")],
                    bits: Some(&[
                        (0, "A5"),
                        (1, "A6"),
                        (2, "A7"),
                        (3, "B2"),
                        (4, "B3"),
                        (5, "B4"),
                        (6, "B5"),
                        (7, "B6"),
                        (8, "B7"),
                        (9, "B8"),
                        (10, "B9"),
                        (11, "B10"),
                        (12, "C1"),
                        (13, "C2"),
                        (14, "C3"),
                        (15, "C4"),
                        (16, "C5"),
                        (17, "C6"),
                        (18, "C7"),
                        (19, "C8"),
                        (20, "C9"),
                        (21, "C10"),
                        (22, "C11"),
                        (23, "D1"),
                        (24, "D2"),
                        (25, "D3"),
                        (26, "D4"),
                        (27, "D5"),
                        (28, "D6"),
                        (29, "D7"),
                        (30, "D8"),
                        (31, "D9"),
                        (32, "D10"),
                        (33, "D11"),
                        (34, "E1"),
                        (35, "E2"),
                        (36, "E3"),
                        (37, "E4"),
                        (38, "E5"),
                        (39, "E6"),
                        (40, "E7"),
                        (41, "E8"),
                        (42, "E9"),
                        (43, "E10"),
                        (44, "E11"),
                        (45, "F1"),
                        (46, "F2"),
                        (47, "F3"),
                        (48, "F4"),
                        (49, "F5"),
                        (50, "F6"),
                        (51, "F7"),
                        (52, "F8"),
                        (53, "F9"),
                        (54, "F10"),
                        (55, "F11"),
                        (56, "G1"),
                        (57, "G2"),
                        (58, "G3"),
                        (59, "G4"),
                        (60, "G5"),
                        (61, "G6"),
                        (62, "G7"),
                        (63, "G8"),
                        (64, "G9"),
                        (65, "G10"),
                        (66, "G11"),
                        (67, "H2"),
                        (68, "H3"),
                        (69, "H4"),
                        (70, "H5"),
                        (71, "H6"),
                        (72, "H7"),
                        (73, "H8"),
                        (74, "H9"),
                        (75, "H10"),
                        (76, "I5"),
                        (77, "I6"),
                        (78, "I7"),
                    ]),
                    ..Lookup::EMPTY
                }),
            ]),
        ]),
        tag(0x2021, "AFTracking", &[
            Condition(|cx| {
                !cx.model().starts_with("DSC-")
                    || re!("^DSC-(RX10M4|RX10M5|RX100M6|RX100M7|RX100M5A|HX95|HX99|RX0M2|RX1RM3)").is_match(cx.model())
            }),
            Writable("int8u"),
            PrintMap(&[(0, "Off"), (1, "Face tracking"), (2, "Lock On AF")]),
        ]),
        choice(id(0x2022), &[
            info("FocalPlaneAFPointsUsed", &[
                Condition(|cx| re!("^(ILCE-(5100|6000|7M2))").is_match(cx.model())),
                BitsPerWord(8),
                BitsTotal(208),
                PrintLookup(&Lookup { numbers: &[(0, "(none)")], bits: Some(&[]), ..Lookup::EMPTY }),
            ]),
            info("FocalPlaneAFPointsUsed", &[
                Condition(|cx| cx.model().starts_with("ILCE-7RM2")),
                BitsPerWord(8),
                BitsTotal(416),
                PrintLookup(&Lookup { numbers: &[(0, "(none)")], bits: Some(&[]), ..Lookup::EMPTY }),
            ]),
        ]),
        tag(0x2023, "MultiFrameNREffect", &[Writable("int32u"), PrintMap(&[(0, "Normal"), (1, "High")])]),
        tag(0x2026, "WBShiftAB_GM_Precise", &[
            Count(2),
            Writable("int32s"),
            PrintConv(|v, _| {
                let v = v.words().map(|t| t / 1000);
                sprintf!("%.2f %.2f", v[0], v[1])
            }),
        ]),
        tag(0x2027, "FocusLocation", &[Count(4), Writable("int16u")]),
        tag(0x2028, "VariableLowPassFilter", &[
            Count(2),
            Writable("int16u"),
            PrintText(&[
                ("0 0", "n/a"),
                ("1 0", "Off"),
                ("1 1", "Standard"),
                ("1 2", "High"),
                ("65535 65535", "n/a"),
            ]),
        ]),
        tag(0x2029, "RAWFileType", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Compressed RAW"),
                (1, "Uncompressed RAW"),
                (2, "Lossless Compressed RAW"),
                (3, "Compressed RAW 2"),
                (65535, "n/a"),
            ]),
        ]),
        tag(0x202a, "Tag202a", &[StartsWith(b"\x01"), SubTable(&TAG202A)]),
        tag(0x202b, "PrioritySetInAWB", &[
            Writable("int8u"),
            PrintMap(&[(0, "Standard"), (1, "Ambience"), (2, "White")]),
        ]),
        tag(0x202c, "MeteringMode2", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0x100, "Multi-segment"),
                (0x200, "Center-weighted average"),
                (0x301, "Spot (Standard)"),
                (0x302, "Spot (Large)"),
                (0x400, "Average"),
                (0x500, "Highlight"),
            ]),
        ]),
        tag(0x202d, "ExposureStandardAdjustment", &[
            Writable("rational64s"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x202e, "Quality", &[
            Count(2),
            Writable("int16u"),
            PrintText(&[
                ("0 0", "n/a"),
                ("0 1", "Standard"),
                ("0 2", "Fine"),
                ("0 3", "Extra Fine"),
                ("0 4", "Light"),
                ("1 0", "RAW"),
                ("1 1", "RAW + Standard"),
                ("1 2", "RAW + Fine"),
                ("1 3", "RAW + Extra Fine"),
                ("1 4", "RAW + Light"),
                ("2 0", "S-size RAW"),
                ("2 1", "S-size RAW + Standard"),
                ("2 2", "S-size RAW + Fine"),
                ("2 3", "S-size RAW + Extra Fine"),
                ("2 4", "S-size RAW + Light"),
                ("3 0", "M-size RAW"),
                ("3 1", "M-size RAW + Standard"),
                ("3 2", "M-size RAW + Fine"),
                ("3 3", "M-size RAW + Extra Fine"),
                ("3 4", "M-size RAW + Light"),
                ("4 0", "Compressed RAW"),
                ("4 1", "Compressed RAW + Standard"),
                ("4 2", "Compressed RAW + Fine"),
                ("4 3", "Compressed RAW + Extra Fine"),
                ("4 4", "Compressed RAW + Light"),
                ("5 0", "Compressed (HQ) RAW"),
                ("5 1", "Compressed (HQ) RAW + Standard"),
                ("5 2", "Compressed (HQ) RAW + Fine"),
                ("5 3", "Compressed (HQ) RAW + Extra Fine"),
                ("5 4", "Compressed (HQ) RAW + Light"),
            ]),
        ]),
        tag(0x202f, "PixelShiftInfo", &[
            Writable("undef"),
            RawConv(|v, _| {
                let (a, b, c) = (get32u(v, 0), get8u(v, 4), get8u(v, 5));
                sprintf!(
                    "%.2d%.2d%.2d%.2d %d %d 0x%x",
                    &a >> 17 & 0x1f,
                    &a >> 12 & 0x1f,
                    &a >> 6 & 0x3f,
                    &a & 0x3f,
                    b,
                    c,
                    &a >> 22,
                )
            }),
            RawConvInv(|v, _| {
                let [a, b, c, d] = v.first_words();
                let a = re!("..").find_all(&a);
                if a.len() != 4 {
                    return Undef;
                }
                cat![
                    set32u(hex(&d) << 22 | &a[0] << 17 | &a[1] << 12 | &a[2] << 6 | &a[3]),
                    chr((b & 0xff).to_int()),
                    chr((c & 0xff).to_int()),
                ]
            }),
            PrintLookup(&Lookup { texts: &[("00000000 0 0 0x0", "n/a")], other: Some(pixel_shift), ..Lookup::EMPTY }),
        ]),
        tag(0x2031, "SerialNumber", &[
            Writable("string"),
            ValueConv(|v, _| {
                let v = re!(r"(\d{2})(\d{2})(\d{2})(\d{2})").replace(v, "$4$3$2$1");
                re!("^0").replace(&v, "")
            }),
            ValueConvInv(|v, _| {
                let mut v = v.clone();
                if v.len() == 7 {
                    v = cat!["0", v];
                }
                v = re!(r"(\d{2})(\d{2})(\d{2})(\d{2})").replace(&v, "$4$3$2$1");
                v
            }),
            PrintConv(|v, _| sprintf!("%.8d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2032, "Shadows", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2033, "Highlights", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2034, "Fade", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2035, "SharpnessRange", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2036, "Clarity", &[
            Writable("int32s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x2037, "FocusFrameSize", &[
            Format("int16u"),
            Count(3),
            PrintConv(|v, _| {
                let a = v.words();
                if a[2].truthy() { sprintf!("%3dx%3d", a[0], a[1]) } else { "n/a".into() }
            }),
            PrintConvInv(|v, _| {
                if let Some(c) = re!(r"(\d+)x(\d+)").captures(v) {
                    cat![c[1], " ", c[2], " 257"]
                } else {
                    "0 0 0".into()
                }
            }),
        ]),
        tag(0x2039, "JPEG-HEIFSwitch", &[Writable("int16u"), PrintMap(&[(0, "JPEG"), (1, "HEIF"), (65535, "n/a")])]),
        tag(0x2044, "HiddenInfo", &[SubTable(&HIDDEN_INFO)]),
        tag(0x204a, "FocusLocation2", &[Count(4), Writable("int16u")]),
        tag(0x205c, "StepCropShooting", &[
            Condition(|cx| re!(r"^(DSC-RX1RM3)\b").is_match(cx.model())),
            Writable("int8u"),
            PrintMap(&[(0, "35mm (Off)"), (1, "50mm"), (2, "70mm")]),
        ]),
        tag(0x3000, "ShotInfo", &[SubTable(&SHOT_INFO)]),
        tag(0x900b, "Tag900b", &[StartsWith(b"\xae"), SubTable(&TAG900B)]),
        choice(id(0x9050), &[
            info("Tag9050a", &[
                Condition(|cx| {
                    re!(concat!(
                        "^(ILCA-(68|77M2)|ILCE-(3000|3500|5000|5100|6000|7|7M2|7R|7S|QX1)|NEX-(3N|5N|5T|6|7|F3|",
                        r"VG20E|VG30E|VG900)|SLT-(A37|A57|A58|A65|A65V|A77|A77V|A99|A99V))\b",
                    )).is_match(cx.model())
                }),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&TAG9050A) }),
            ]),
            info("Tag9050b", &[
                Condition(|cx| {
                    re!(concat!(
                        "^(ILCE-(6100A?|6300|6400A?|6500|6600|7C|7M3|7RM2|7RM3A?|7RM4A?|7SM2|9|9M2)|ILCA-99M2|",
                        r"ZV-E10)\b",
                    )).is_match(cx.model())
                }),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&TAG9050B) }),
            ]),
            info("Tag9050c", &[
                Condition(|cx| re!(r"^(ILCE-(1\b|7M4|7RM5|7SM3)|ILME-FX3)").is_match(cx.model())),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&TAG9050C) }),
            ]),
            info("Tag9050d", &[
                DataCondition(|cx| {
                    re!(r"^(ILCE-(6700|7CM2|7CR)|ILME-FX2|ZV-(E1|E10M2))\b").is_match(cx.model())
                        || re!("^(ILCE-(1M2|7RM6))").is_match(cx.model()) && cx.data.starts_with("\0\0\0\0\0")
                        || cx.model().starts_with("ILCE-7M5")
                            && cx.get("ShutterType7M5").is_defined()
                            && cx.get("ShutterType7M5") & 0x01 == 0
                }),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&TAG9050D) }),
            ]),
            info("Sony_0x9050", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        choice(id(0x9400), &[
            info("Tag9400a", &[
                DataCondition(|cx| {
                    re!(r"^[\x07\x09\x0a]").is_match(cx.data)
                        || re!(r"^[\x5e\xe7\x04]").is_match(cx.data) && cx.keep("DoubleCipher", 1).truthy()
                }),
                SubTable(&TAG9400A),
            ]),
            info("Tag9400b", &[StartsWith(b"\x0c"), SubTable(&TAG9400B)]),
            info("Tag9400c", &[
                DataCondition(|cx| re!(r"^[\x23\x24\x26\x28\x31\x32\x33\x34\x41\x43]").is_match(cx.data)),
                SubTable(&TAG9400C),
            ]),
            info("Sony_0x9400", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        tag(0x9401, "Tag9401", &[SubTable(&TAG9401)]),
        choice(id(0x9402), &[
            info("Tag9402", &[
                DataCondition(|cx| {
                    !re!("^(SLT-|HV|ILCA-)").is_match(cx.model()) && !re!(r"^[\x05\xff]").is_match(cx.data)
                }),
                SubTable(&TAG9402),
            ]),
            info("Sony_0x9402", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        tag(0x9403, "Tag9403", &[SubTable(&TAG9403)]),
        choice(id(0x9404), &[
            info("Tag9404a", &[DataCondition(|cx| re!(r"^[\x40\x7d]..\x01").is_match(cx.data)), SubTable(&TAG9404A)]),
            info("Tag9404b", &[
                DataCondition(|cx| re!(r"^[\xe7\xea\xcd\x8a\x70]..\x08").is_match(cx.data)),
                SubTable(&TAG9404B),
            ]),
            info("Tag9404c", &[DataCondition(|cx| re!(r"^\xb6..\x01").is_match(cx.data)), SubTable(&TAG9404C)]),
            info("Sony_0x9404", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        choice(id(0x9405), &[
            info("Tag9405a", &[DataCondition(|cx| re!(r"^[\x1b\x40\x7d]").is_match(cx.data)), SubTable(&TAG9405A)]),
            info("Tag9405b", &[
                DataCondition(|cx| re!(r"^[\x3a\xb3\x7e\x9a\x25\xe1\x76\x8b]").is_match(cx.data)),
                SubTable(&TAG9405B),
            ]),
            info("Sony_0x9405", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        choice(id(0x9406), &[
            info("Tag9406", &[
                DataCondition(|cx| re!(r"(?s)^[\x01\x08\x1b].[\x08\x1b]").is_match(cx.data)),
                SubTable(&TAG9406),
            ]),
            info("Tag9406b", &[DataCondition(|cx| re!(r"^[\x40]").is_match(cx.data)), SubTable(&TAG9406B)]),
            info("Sony_0x9406", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        tag(0x9407, "Sony_0x9407", &[
            Unknown,
            Hidden,
            RawConv(|v, _| decipher(&v.to_str(), false).into()),
            ValueConv(|v, _| hex_text(v)),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        tag(0x9408, "Sony_0x9408", &[
            Unknown,
            Hidden,
            RawConv(|v, _| decipher(&v.to_str(), false).into()),
            ValueConv(|v, _| hex_text(v)),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        tag(0x9409, "Sony_0x9409", &[
            Unknown,
            Hidden,
            RawConv(|v, _| decipher(&v.to_str(), false).into()),
            ValueConv(|v, _| hex_text(v)),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        choice(id(0x940a), &[
            info("Tag940a", &[Condition(|cx| re!("^(SLT-|HV)").is_match(cx.model())), SubTable(&TAG940A)]),
            info("Sony_0x940a", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        tag(0x940b, "Sony_0x940b", &[
            Unknown,
            Hidden,
            RawConv(|v, _| decipher(&v.to_str(), false).into()),
            ValueConv(|v, _| hex_text(v)),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        choice(id(0x940c), &[
            info("Tag940c", &[
                Condition(|cx| re!(r"^(NEX-|ILCE-|ILME-|Lunar|ZV-E10|ZV-E10M2|ZV-E1)\b").is_match(cx.model())),
                SubTable(&TAG940C),
            ]),
            info("Sony_0x940c", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        tag(0x940d, "Sony_0x940d", &[
            Unknown,
            Hidden,
            RawConv(|v, _| decipher(&v.to_str(), false).into()),
            ValueConv(|v, _| hex_text(v)),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        choice(id(0x940e), &[
            info("AFInfo", &[Condition(|cx| re!("^(SLT-|HV|ILCA-)").is_match(cx.model())), SubTable(&AF_INFO)]),
            info("Tag940e", &[Condition(|cx| re!("^(NEX-|ILCE-|Lunar)").is_match(cx.model())), SubTable(&TAG940E)]),
            info("Sony_0x940e", &[
                Unknown,
                Hidden,
                RawConv(|v, _| decipher(&v.to_str(), false).into()),
                ValueConv(|v, _| hex_text(v)),
                PrintConv(|v, cx| cx.limit_long_values(v)),
            ]),
        ]),
        tag(0x940f, "Sony_0x940f", &[
            Unknown,
            Hidden,
            RawConv(|v, _| decipher(&v.to_str(), false).into()),
            ValueConv(|v, _| hex_text(v)),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        tag(0x9411, "Sony_0x9411", &[
            Unknown,
            Hidden,
            RawConv(|v, _| decipher(&v.to_str(), false).into()),
            ValueConv(|v, _| hex_text(v)),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        tag(0x9416, "Sony_0x9416", &[SubTable(&TAG9416)]),
        tag(0xb000, "FileFormat", &[
            Count(4),
            Writable("int8u"),
            RawConv(|v, cx| {
                if v == "1 0 0 0" {
                    cx.tiff_type = "SR2".into();
                    cx.override_file_type("SR2", None, None);
                }
                v.clone()
            }),
            PrintText(&[
                ("0 0 0 2", "JPEG"),
                ("1 0 0 0", "SR2"),
                ("2 0 0 0", "ARW 1.0"),
                ("3 0 0 0", "ARW 2.0"),
                ("3 1 0 0", "ARW 2.1"),
                ("3 2 0 0", "ARW 2.2"),
                ("3 3 0 0", "ARW 2.3"),
                ("3 3 1 0", "ARW 2.3.1"),
                ("3 3 2 0", "ARW 2.3.2"),
                ("3 3 3 0", "ARW 2.3.3"),
                ("3 3 5 0", "ARW 2.3.5"),
                ("4 0 0 0", "ARW 4.0"),
                ("4 0 1 0", "ARW 4.0.1"),
                ("5 0 0 0", "ARW 5.0"),
                ("5 0 1 0", "ARW 5.0.1"),
                ("6 0 0 0", "ARW 6.0"),
            ]),
        ]),
        tag(0xb001, "SonyModelID", &[
            Writable("int16u"),
            PrintMap(&[
                (2, "DSC-R1"),
                (256, "DSLR-A100"),
                (257, "DSLR-A900"),
                (258, "DSLR-A700"),
                (259, "DSLR-A200"),
                (260, "DSLR-A350"),
                (261, "DSLR-A300"),
                (262, "DSLR-A900 (APS-C mode)"),
                (263, "DSLR-A380/A390"),
                (264, "DSLR-A330"),
                (265, "DSLR-A230"),
                (266, "DSLR-A290"),
                (269, "DSLR-A850"),
                (270, "DSLR-A850 (APS-C mode)"),
                (273, "DSLR-A550"),
                (274, "DSLR-A500"),
                (275, "DSLR-A450"),
                (278, "NEX-5"),
                (279, "NEX-3"),
                (280, "SLT-A33"),
                (281, "SLT-A55 / SLT-A55V"),
                (282, "DSLR-A560"),
                (283, "DSLR-A580"),
                (284, "NEX-C3"),
                (285, "SLT-A35"),
                (286, "SLT-A65 / SLT-A65V"),
                (287, "SLT-A77 / SLT-A77V"),
                (288, "NEX-5N"),
                (289, "NEX-7"),
                (290, "NEX-VG20E"),
                (291, "SLT-A37"),
                (292, "SLT-A57"),
                (293, "NEX-F3"),
                (294, "SLT-A99 / SLT-A99V"),
                (295, "NEX-6"),
                (296, "NEX-5R"),
                (297, "DSC-RX100"),
                (298, "DSC-RX1"),
                (299, "NEX-VG900"),
                (300, "NEX-VG30E"),
                (302, "ILCE-3000 / ILCE-3500"),
                (303, "SLT-A58"),
                (305, "NEX-3N"),
                (306, "ILCE-7"),
                (307, "NEX-5T"),
                (308, "DSC-RX100M2"),
                (309, "DSC-RX10"),
                (310, "DSC-RX1R"),
                (311, "ILCE-7R"),
                (312, "ILCE-6000"),
                (313, "ILCE-5000"),
                (317, "DSC-RX100M3"),
                (318, "ILCE-7S"),
                (319, "ILCA-77M2"),
                (339, "ILCE-5100"),
                (340, "ILCE-7M2"),
                (341, "DSC-RX100M4"),
                (342, "DSC-RX10M2"),
                (344, "DSC-RX1RM2"),
                (346, "ILCE-QX1"),
                (347, "ILCE-7RM2"),
                (350, "ILCE-7SM2"),
                (353, "ILCA-68"),
                (354, "ILCA-99M2"),
                (355, "DSC-RX10M3"),
                (356, "DSC-RX100M5"),
                (357, "ILCE-6300"),
                (358, "ILCE-9"),
                (360, "ILCE-6500"),
                (362, "ILCE-7RM3"),
                (363, "ILCE-7M3"),
                (364, "DSC-RX0"),
                (365, "DSC-RX10M4"),
                (366, "DSC-RX100M6"),
                (367, "DSC-HX99"),
                (369, "DSC-RX100M5A"),
                (371, "ILCE-6400"),
                (372, "DSC-RX0M2"),
                (373, "DSC-HX95"),
                (374, "DSC-RX100M7"),
                (375, "ILCE-7RM4"),
                (376, "ILCE-9M2"),
                (378, "ILCE-6600"),
                (379, "ILCE-6100"),
                (380, "ZV-1"),
                (381, "ILCE-7C"),
                (382, "ZV-E10"),
                (383, "ILCE-7SM3"),
                (384, "ILCE-1"),
                (385, "ILME-FX3"),
                (386, "ILCE-7RM3A"),
                (387, "ILCE-7RM4A"),
                (388, "ILCE-7M4"),
                (389, "ZV-1F"),
                (390, "ILCE-7RM5"),
                (391, "ILME-FX30"),
                (392, "ILCE-9M3"),
                (393, "ZV-E1"),
                (394, "ILCE-6700"),
                (395, "ZV-1M2"),
                (396, "ILCE-7CR"),
                (397, "ILCE-7CM2"),
                (398, "ILX-LR1"),
                (399, "ZV-E10M2"),
                (400, "ILCE-1M2"),
                (401, "DSC-RX1RM3"),
                (402, "ILCE-6400A"),
                (403, "ILCE-6100A"),
                (404, "DSC-RX100M7A"),
                (406, "ILME-FX2"),
                (407, "ILCE-7M5"),
                (408, "ZV-1A"),
                (410, "ILCE-7RM6"),
                (411, "DSC-RX10M5"),
            ]),
        ]),
        tag(0xb020, "CreativeStyle", &[
            Writable("string"),
            PrintLookup(&Lookup {
                texts: &[
                    ("AdobeRGB", "Adobe RGB"),
                    ("Autumnleaves", "Autumn Leaves"),
                    ("BW", "B&W"),
                    ("Clear", "Clear"),
                    ("Deep", "Deep"),
                    ("FL", "FL"),
                    ("IN", "IN"),
                    ("Landscape", "Landscape"),
                    ("Light", "Light"),
                    ("Neutral", "Neutral"),
                    ("Nightview", "Night View/Portrait"),
                    ("None", "None"),
                    ("Portrait", "Portrait"),
                    ("Real", "Real"),
                    ("SH", "SH"),
                    ("Sepia", "Sepia"),
                    ("Standard", "Standard"),
                    ("Sunset", "Sunset"),
                    ("VV2", "Vivid 2"),
                    ("Vivid", "Vivid"),
                ],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0xb021, "ColorTemperature", &[
            Writable("int32u"),
            PrintConv(|v, _| {
                if v.truthy() {
                    if v == 0xffffffff { "n/a".into() } else { v.clone() }
                } else {
                    "Auto".into()
                }
            }),
            PrintConvInv(|v, _| {
                if re!("(?i)Auto").is_match(v) {
                    0.into()
                } else if v == "n/a" {
                    Value::Int(0xffffffff)
                } else {
                    v.clone()
                }
            }),
        ]),
        tag(0xb022, "ColorCompensationFilter", &[Format("int32s"), Writable("int32u")]),
        tag(0xb023, "SceneMode", &[Writable("int32u"), PrintMap(minolta::MINOLTA_SCENE_MODE)]),
        tag(0xb024, "ZoneMatching", &[
            Writable("int32u"),
            PrintMap(&[(0, "ISO Setting Used"), (1, "High Key"), (2, "Low Key")]),
        ]),
        tag(0xb025, "DynamicRangeOptimizer", &[
            Writable("int32u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Standard"),
                (2, "Advanced Auto"),
                (3, "Auto"),
                (8, "Advanced Lv1"),
                (9, "Advanced Lv2"),
                (10, "Advanced Lv3"),
                (11, "Advanced Lv4"),
                (12, "Advanced Lv5"),
                (16, "Lv1"),
                (17, "Lv2"),
                (18, "Lv3"),
                (19, "Lv4"),
                (20, "Lv5"),
                (21, "Lv6"),
                (22, "Lv7"),
                (23, "Lv8"),
            ]),
        ]),
        tag(0xb026, "ImageStabilization", &[
            Writable("int32u"),
            PrintMap(&[(0, "Off"), (1, "On"), (4294967295, "n/a")]),
        ]),
        tag(0xb027, "LensType", &[
            Writable("int32u"),
            ValueConvInv(|v, _| if v & 0xff00 == 0x8000 { 65535.into() } else { int(v) }),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0xb028, "MinoltaMakerNote", &[
            DataCondition(|cx| cx.data != "\0\0\0\0"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&minolta::MAIN) }),
            SubIfd(1),
        ]),
        tag(0xb029, "ColorMode", &[Writable("int32u"), PrintMap(minolta::SONY_COLOR_MODE)]),
        tag(0xb02a, "LensSpec", &[
            Format("undef"),
            Count(8),
            Writable("int8u"),
            ValueConv(|v, _| conv_lens_spec(v)),
            ValueConvInv(|v, _| conv_inv_lens_spec(v)),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, false)),
        ]),
        tag(0xb02b, "FullImageSize", &[
            Count(2),
            Writable("int32u"),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            ValueConvInv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
            PrintConvInv(|v, _| v.tr("x", " ", "")),
        ]),
        tag(0xb02c, "PreviewImageSize", &[
            Count(2),
            Writable("int32u"),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            ValueConvInv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
            PrintConvInv(|v, _| v.tr("x", " ", "")),
        ]),
        tag(0xb040, "Macro", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            PrintMap(&[(0, "Off"), (1, "On"), (2, "Close Focus"), (65535, "n/a")]),
        ]),
        tag(0xb041, "ExposureMode", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            PrintMap(&[
                (0, "Program AE"),
                (1, "Portrait"),
                (2, "Beach"),
                (3, "Sports"),
                (4, "Snow"),
                (5, "Landscape"),
                (6, "Auto"),
                (7, "Aperture-priority AE"),
                (8, "Shutter speed priority AE"),
                (9, "Night Scene / Twilight"),
                (10, "Hi-Speed Shutter"),
                (11, "Twilight Portrait"),
                (12, "Soft Snap/Portrait"),
                (13, "Fireworks"),
                (14, "Smile Shutter"),
                (15, "Manual"),
                (18, "High Sensitivity"),
                (19, "Macro"),
                (20, "Advanced Sports Shooting"),
                (29, "Underwater"),
                (33, "Food"),
                (34, "Sweep Panorama"),
                (35, "Handheld Night Shot"),
                (36, "Anti Motion Blur"),
                (37, "Pet"),
                (38, "Backlight Correction HDR"),
                (39, "Superior Auto"),
                (40, "Background Defocus"),
                (41, "Soft Skin"),
                (42, "3D Image"),
                (65535, "n/a"),
            ]),
        ]),
        tag(0xb042, "FocusMode", &[
            DataCondition(|cx| {
                cx.keep("TagB042", get16u(cx.data, 0)).truthy()
                    && (!cx.get("MetaVersion").truthy() || cx.get("MetaVersion") != "DC7303320222000")
            }),
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            PrintMap(&[(1, "AF-S"), (2, "AF-C"), (4, "Permanent-AF"), (65535, "n/a")]),
        ]),
        choice(id(0xb043), &[
            info("AFAreaMode", &[
                Condition(|cx| !cx.get("MetaVersion").truthy() || cx.get("MetaVersion") != "DC7303320222000"),
                Writable("int16u"),
                RawConv(|v, _| unless(v == 65535, v)),
                PrintMap(&[
                    (0, "Default"),
                    (1, "Multi"),
                    (2, "Center"),
                    (3, "Spot"),
                    (4, "Flexible Spot"),
                    (6, "Touch"),
                    (14, "Tracking"),
                    (15, "Face Tracking"),
                    (65535, "n/a"),
                ]),
            ]),
            info("AFAreaMode", &[
                Condition(|cx| cx.get("TagB042").truthy() && cx.get("TagB042") != 0),
                Writable("int16u"),
                PrintMap(&[
                    (0, "Multi"),
                    (1, "Center"),
                    (2, "Spot"),
                    (3, "Flexible Spot"),
                    (10, "Selective (for Miniature effect)"),
                    (14, "Tracking"),
                    (15, "Face Tracking"),
                    (255, "Manual"),
                ]),
            ]),
        ]),
        tag(0xb044, "AFIlluminator", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            PrintMap(&[(0, "Off"), (1, "Auto"), (65535, "n/a")]),
        ]),
        tag(0xb047, "JPEGQuality", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            PrintMap(&[(0, "Standard"), (1, "Fine"), (2, "Extra Fine"), (65535, "n/a")]),
        ]),
        tag(0xb048, "FlashLevel", &[
            Writable("int16s"),
            RawConv(|v, cx| unless(v == -1 && re!(r"DSLR-A100\b").is_match(cx.model()), v)),
            PrintMap(&[
                (-32768, "Low"),
                (-9, "-9/3"),
                (-8, "-8/3"),
                (-7, "-7/3"),
                (-6, "-6/3"),
                (-5, "-5/3"),
                (-4, "-4/3"),
                (-3, "-3/3"),
                (-2, "-2/3"),
                (-1, "-1/3"),
                (0, "Normal"),
                (1, "+1/3"),
                (2, "+2/3"),
                (3, "+3/3"),
                (4, "+4/3"),
                (5, "+5/3"),
                (6, "+6/3"),
                (9, "+9/3"),
                (128, "n/a"),
                (32767, "High"),
            ]),
        ]),
        tag(0xb049, "ReleaseMode", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            PrintMap(&[
                (0, "Normal"),
                (2, "Continuous"),
                (5, "Exposure Bracketing"),
                (6, "White Balance Bracketing"),
                (8, "DRO Bracketing"),
                (65535, "n/a"),
            ]),
        ]),
        tag(0xb04a, "SequenceNumber", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            PrintLookup(&Lookup {
                numbers: &[(0, "Single"), (65535, "n/a")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0xb04b, "Anti-Blur", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            PrintMap(&[(0, "Off"), (1, "On (Continuous)"), (2, "On (Shooting)"), (65535, "n/a")]),
        ]),
        tag(0xb04e, "FocusMode", &[
            Condition(|cx| cx.get("MetaVersion").truthy() && cx.get("MetaVersion") == "DC7303320222000"),
            Writable("int16u"),
            PrintMap(&[(0, "Manual"), (2, "AF-S"), (3, "AF-C"), (5, "Semi-manual"), (6, "DMF")]),
        ]),
        tag(0xb04f, "DynamicRangeOptimizer", &[
            Priority(0),
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Standard"), (2, "Plus")]),
        ]),
        tag(0xb050, "HighISONoiseReduction2", &[
            Condition(|cx| re!("^(DSC-|Stellar)").is_match(cx.model())),
            Writable("int16u"),
            PrintMap(&[(0, "Normal"), (1, "High"), (2, "Low"), (3, "Off"), (65535, "n/a")]),
        ]),
        tag(0xb052, "IntelligentAuto", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On"), (2, "Advanced")])]),
        tag(0xb054, "WhiteBalance", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Auto"),
                (4, "Custom"),
                (5, "Daylight"),
                (6, "Cloudy"),
                (7, "Cool White Fluorescent"),
                (8, "Day White Fluorescent"),
                (9, "Daylight Fluorescent"),
                (10, "Incandescent2"),
                (11, "Warm White Fluorescent"),
                (14, "Incandescent"),
                (15, "Flash"),
                (17, "Underwater 1 (Blue Water)"),
                (18, "Underwater 2 (Green Water)"),
                (19, "Underwater Auto"),
            ]),
        ]),
    ],
    ..TableDef::new("Sony::Main")
};

/// Possible metering information.
pub static METER_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "MeterInfo1Row1", &[
            Format("int32u[27]"),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(108, "MeterInfo1Row2", &[
            Format("int32u[27]"),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(216, "MeterInfo1Row3", &[
            Format("int32u[27]"),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(324, "MeterInfo1Row4", &[
            Format("int32u[27]"),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(432, "MeterInfo1Row5", &[
            Format("int32u[27]"),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(540, "MeterInfo1Row6", &[
            Format("int32u[27]"),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(648, "MeterInfo1Row7", &[
            Format("int32u[27]"),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(756, "MeterInfo2Row1", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(888, "MeterInfo2Row2", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1020, "MeterInfo2Row3", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1152, "MeterInfo2Row4", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1284, "MeterInfo2Row5", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1416, "MeterInfo2Row6", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1548, "MeterInfo2Row7", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1680, "MeterInfo2Row8", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(1812, "MeterInfo2Row9", &[
            Format("int32u[33]"),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::binary_rw("Sony::MeterInfo")
};

/// Possible metering information.
pub static METER_INFO9: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "MeterInfo1Row1", &[
            Format("undef[90]"),
            ValueConv(|v, _| conv_meter(v, 9)),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
        ]),
        tag(90, "MeterInfo1Row2", &[
            Format("undef[90]"),
            ValueConv(|v, _| conv_meter(v, 9)),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
        ]),
        tag(180, "MeterInfo1Row3", &[
            Format("undef[90]"),
            ValueConv(|v, _| conv_meter(v, 9)),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
        ]),
        tag(270, "MeterInfo1Row4", &[
            Format("undef[90]"),
            ValueConv(|v, _| conv_meter(v, 9)),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
        ]),
        tag(360, "MeterInfo1Row5", &[
            Format("undef[90]"),
            ValueConv(|v, _| conv_meter(v, 9)),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
        ]),
        tag(450, "MeterInfo1Row6", &[
            Format("undef[90]"),
            ValueConv(|v, _| conv_meter(v, 9)),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
        ]),
        tag(540, "MeterInfo1Row7", &[
            Format("undef[90]"),
            ValueConv(|v, _| conv_meter(v, 9)),
            PrintConv(|v, _| meter_info(v, "%19d %4d %6d", 8)),
        ]),
        tag(630, "MeterInfo2Row1", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
        tag(740, "MeterInfo2Row2", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
        tag(850, "MeterInfo2Row3", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
        tag(960, "MeterInfo2Row4", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
        tag(1070, "MeterInfo2Row5", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
        tag(1180, "MeterInfo2Row6", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
        tag(1290, "MeterInfo2Row7", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
        tag(1400, "MeterInfo2Row8", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
        tag(1510, "MeterInfo2Row9", &[
            Format("undef[110]"),
            ValueConv(|v, _| conv_meter(v, 11)),
            PrintConv(|v, _| meter_info(v, "%3d %4d %6d", 10)),
        ]),
    ],
    ..TableDef::binary_rw("Sony::MeterInfo9")
};

/// More camera setting information - many of these tags are the same as in CameraSettings3.
pub static MORE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_more_info),
    write: Some(write_more_info),
    tags: &[
        tag(0x0001, "MoreSettings", &[SubTable(&MORE_SETTINGS)]),
        choice(id(0x0002), &[
            info("FaceInfo", &[
                Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
                SubTable(&FACE_INFO),
            ]),
            info("FaceInfoA", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
                SubTable(&FACE_INFO_A),
            ]),
        ]),
        tag(0x0107, "TiffMeteringImage", &[ValueConv(|v, cx| {
            if v.len() < 7200 {
                return Undef;
            }
            if !cx.option("Binary").truthy() {
                return binary("Binary data 7404 bytes");
            }
            // (these are numbers with 10 bits)
            metering_image(v, 40, [0, 1200, 2400], |n| u16::from_le_bytes(n) << 6)
        })]),
        tag(0x0201, "MoreInfo0201", &[SubTable(&MORE_INFO0201)]),
        tag(0x0401, "MoreInfo0401", &[SubTable(&MORE_INFO0401)]),
    ],
    ..TableDef::new("Sony::MoreInfo")
};

pub static MORE_INFO0201: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(283, "ImageCount", &[
            Condition(|cx| !re!("^DSLR-A(450|500|550)$").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(293, "ShutterCount", &[
            Condition(|cx| !re!("^DSLR-A(450|500|550)$").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(330, "ShutterCount", &[
            Condition(|cx| re!("^DSLR-A(450|500|550)$").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
    ],
    ..TableDef::binary_rw("Sony::MoreInfo0201")
};

pub static MORE_INFO0401: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[tag(1102, "ShotNumberSincePowerUp", &[
        Condition(|cx| !re!("^NEX-(3|5)$").is_match(cx.model())),
        Format("int32u"),
        RawConv(|v, _| v & 0x00ffffff),
    ])],
    ..TableDef::binary_rw("Sony::MoreInfo0401")
};

/// More camera setting information - many of these tags are the same as in CameraSettings3.
pub static MORE_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(1, "DriveMode2", &[
            PrintHex,
            PrintMap(&[
                (0x10, "Single Frame"),
                (0x21, "Continuous High"),
                (0x22, "Continuous Low"),
                (0x30, "Speed Priority Continuous"),
                (0x51, "Self-timer 10 sec"),
                (0x52, "Self-timer 2 sec, Mirror Lock-up"),
                (0x71, "Continuous Bracketing 0.3 EV"),
                (0x75, "Continuous Bracketing 0.7 EV"),
                (0x91, "White Balance Bracketing Low"),
                (0x92, "White Balance Bracketing High"),
                (0xc0, "Remote Commander"),
            ]),
        ]),
        tag(2, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM2)]),
        tag(3, "MeteringMode", &[PrintMap(&[(1, "Multi-segment"), (2, "Center-weighted average"), (3, "Spot")])]),
        tag(4, "DynamicRangeOptimizerSetting", &[PrintMap(&[(1, "Off"), (16, "On (Auto)"), (17, "On (Manual)")])]),
        tag(5, "DynamicRangeOptimizerLevel", &[]),
        tag(6, "ColorSpace", &[PrintMap(&[(1, "sRGB"), (2, "Adobe RGB")])]),
        tag(7, "CreativeStyleSetting", &[PrintMap(&[
            (16, "Standard"),
            (32, "Vivid"),
            (64, "Portrait"),
            (80, "Landscape"),
            (96, "B&W"),
            (160, "Sunset"),
        ])]),
        tag(8, "ContrastSetting", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(9, "SaturationSetting", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(10, "SharpnessSetting", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(13, "WhiteBalanceSetting", &[PrintHex, PrintMap(WHITE_BALANCE_SETTING)]),
        tag(14, "ColorTemperatureSetting", &[
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " K"]),
            PrintConvInv(|v, _| re!("(?i) ?K$").replace(v, "")),
        ]),
        tag(15, "ColorCompensationFilterSet", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(16, "FlashMode", &[PrintMap(&[
            (1, "Flash Off"),
            (16, "Autoflash"),
            (17, "Fill-flash"),
            (18, "Slow Sync"),
            (19, "Rear Sync"),
            (20, "Wireless"),
        ])]),
        tag(17, "LongExposureNoiseReduction", &[PrintMap(&[(1, "Off"), (16, "On")])]),
        tag(18, "HighISONoiseReduction", &[PrintMap(&[(16, "Low"), (17, "High"), (19, "Auto")])]),
        tag(19, "FocusMode", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(17, "AF-S"), (18, "AF-C"), (19, "AF-A"), (32, "Manual"), (48, "DMF")]),
        ]),
        tag(21, "MultiFrameNoiseReduction", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(0, "n/a"), (1, "Off"), (16, "On"), (255, "None")]),
        ]),
        tag(22, "HDRSetting", &[PrintMap(&[(1, "Off"), (16, "On (Auto)"), (17, "On (Manual)")])]),
        tag(23, "HDRLevel", &[PrintMap(&[
            (33, "1 EV"),
            (34, "1.5 EV"),
            (35, "2 EV"),
            (36, "2.5 EV"),
            (37, "3 EV"),
            (38, "3.5 EV"),
            (39, "4 EV"),
            (40, "5 EV"),
            (41, "6 EV"),
        ])]),
        tag(24, "ViewingMode", &[PrintMap(&[
            (16, "ViewFinder"),
            (33, "Focus Check Live View"),
            (34, "Quick AF Live View"),
        ])]),
        tag(25, "FaceDetection", &[PrintMap(&[(1, "Off"), (16, "On")])]),
        tag(26, "CustomWB_RBLevels", &[Format("int16uRev[2]")]),
        choice(id(30), &[
            info("BrightnessValue", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                ValueConv(|v, _| (v - 106) / 8),
                ValueConvInv(|v, _| v * 8 + 106),
            ]),
            info("ExposureCompensationSet", &[
                ValueConv(|v, _| (v - 128) / 24),
                ValueConvInv(|v, _| int(v * 24 + 128.5)),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
        ]),
        choice(id(31), &[
            info("ISO", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                ValueConv(|v, _| if v.truthy() { exp((v / 8 - 6) * LN_2) * 100 } else { v.clone() }),
                ValueConvInv(|v, _| if v.truthy() { 8 * (ln(v / 100) / LN_2 + 6) } else { v.clone() }),
                PrintConv(|v, _| if v.truthy() { sprintf!("%.0f", v) } else { "Auto".into() }),
                PrintConvInv(|v, _| if re!("(?i)auto").is_match(v) { 0.into() } else { v.clone() }),
            ]),
            info("FlashExposureCompSet", &[
                Description("Flash Exposure Comp. Setting"),
                ValueConv(|v, _| (v - 128) / 24),
                ValueConvInv(|v, _| int(v * 24 + 128.5)),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
        ]),
        choice(id(32), &[
            info("FNumber", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                ValueConv(|v, _| pow(2, (v / 8 - 1) / 2)),
                ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
                PrintConv(|v, _| print_f_number(v)),
                PrintConvInv(|v, _| v.clone()),
            ]),
            info("LiveViewAFMethod", &[
                Condition(|cx| !re!("^NEX-(3|5|5C)").is_match(cx.model())),
                PrintMap(&[(0, "n/a"), (1, "Phase-detect AF"), (2, "Contrast AF")]),
            ]),
        ]),
        choice(id(33), &[
            info("ExposureTime", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                ValueConv(|v, _| if v.truthy() { pow(2, 6 - v / 8) } else { 0.into() }),
                ValueConvInv(|v, _| if v.truthy() { int((6 - ln(v) / LN_2) * 8 + 0.5) } else { 0.into() }),
                PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
                PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
            ]),
            info("ISO", &[
                Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
                ValueConv(|v, _| if v.truthy() { exp((v / 8 - 6) * LN_2) * 100 } else { v.clone() }),
                ValueConvInv(|v, _| if v.truthy() { 8 * (ln(v / 100) / LN_2 + 6) } else { v.clone() }),
                PrintConv(|v, _| if v.truthy() { sprintf!("%.0f", v) } else { "Auto".into() }),
                PrintConvInv(|v, _| if re!("(?i)auto").is_match(v) { 0.into() } else { v.clone() }),
            ]),
        ]),
        tag(34, "FNumber", &[
            Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
            ValueConv(|v, _| pow(2, (v / 8 - 1) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| print_f_number(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        choice(id(35), &[
            info("FocalLength2", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                ValueConv(|v, _| 10 * pow(2, (v - 28) / 16)),
                ValueConvInv(|v, _| if v > 0 { ln(v / 10) / LN_2 * 16 + 28 } else { 0.into() }),
                PrintConv(|v, _| sprintf!("%.1f mm", v)),
                PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
            ]),
            info("ExposureTime", &[
                Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
                ValueConv(|v, _| if v.truthy() { pow(2, 6 - v / 8) } else { 0.into() }),
                ValueConvInv(|v, _| if v.truthy() { int((6 - ln(v) / LN_2) * 8 + 0.5) } else { 0.into() }),
                PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
                PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
            ]),
        ]),
        tag(36, "ExposureCompensation2", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
            Format("int16s"),
            ValueConv(|v, _| v / 8),
            ValueConvInv(|v, _| v * 8),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        choice(id(37), &[
            info("FocalLength2", &[
                Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
                ValueConv(|v, _| 10 * pow(2, (v - 28) / 16)),
                ValueConvInv(|v, _| if v > 0 { ln(v / 10) / LN_2 * 16 + 28 } else { 0.into() }),
                PrintConv(|v, _| sprintf!("%.1f mm", v)),
                PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
            ]),
            info("ISO", &[
                Condition(|cx| !re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                ValueConv(|v, _| if v.truthy() { exp((v / 8 - 6) * LN_2) * 100 } else { v.clone() }),
                ValueConvInv(|v, _| if v.truthy() { 8 * (ln(v / 100) / LN_2 + 6) } else { v.clone() }),
                PrintConv(|v, _| if v.truthy() { sprintf!("%.0f", v) } else { "Auto".into() }),
                PrintConvInv(|v, _| if re!("(?i)auto").is_match(v) { 0.into() } else { v.clone() }),
            ]),
        ]),
        choice(id(38), &[
            info("FlashExposureCompSet2", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                Description("Flash Exposure Comp. Setting 2"),
                Format("int16s"),
                ValueConv(|v, _| v / 8),
                ValueConvInv(|v, _| v * 8),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
            info("ExposureCompensation2", &[
                Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
                Format("int16s"),
                ValueConv(|v, _| v / 8),
                ValueConvInv(|v, _| v * 8),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
            info("FNumber", &[
                ValueConv(|v, _| pow(2, (v / 8 - 1) / 2)),
                ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
                PrintConv(|v, _| print_f_number(v)),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        tag(39, "ExposureTime", &[
            Condition(|cx| !re!("^NEX-(3|5|5C)|DSLR-(A450|A500|A550)").is_match(cx.model())),
            ValueConv(|v, _| if v.truthy() { pow(2, 6 - v / 8) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((6 - ln(v) / LN_2) * 8 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(40, "Orientation2", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
            PrintMap(&[(1, "Horizontal (normal)"), (2, "Rotate 180"), (6, "Rotate 90 CW"), (8, "Rotate 270 CW")]),
        ]),
        choice(id(41), &[
            info("FocusPosition2", &[Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model()))]),
            info("FocalLength2", &[
                Condition(|cx| !re!("^NEX-(3|5|5C)").is_match(cx.model())),
                ValueConv(|v, _| 10 * pow(2, (v - 28) / 16)),
                ValueConvInv(|v, _| if v > 0 { ln(v / 10) / LN_2 * 16 + 28 } else { 0.into() }),
                PrintConv(|v, _| sprintf!("%.1f mm", v)),
                PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
            ]),
        ]),
        choice(id(42), &[
            info("FlashAction", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                PrintMap(&[(0, "Did not fire"), (1, "Fired")]),
            ]),
            info("ExposureCompensation2", &[
                Condition(|cx| !re!("^NEX-(3|5|5C)").is_match(cx.model())),
                Format("int16s"),
                ValueConv(|v, _| v / 8),
                ValueConvInv(|v, _| v * 8),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        tag(43, "FocusPosition2", &[Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model()))]),
        choice(id(44), &[
            info("FocusMode2", &[
                Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                PrintMap(&[(0, "AF"), (1, "MF")]),
            ]),
            info("FlashAction", &[
                Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
                PrintMap(&[(0, "Did not fire"), (1, "Fired")]),
            ]),
            info("FlashExposureCompSet2", &[
                Description("Flash Exposure Comp. Setting 2"),
                Format("int16s"),
                ValueConv(|v, _| v / 8),
                ValueConvInv(|v, _| v * 8),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        choice(id(46), &[
            info("FocusMode2", &[
                Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
                PrintMap(&[(0, "AF"), (1, "MF")]),
            ]),
            info("Orientation2", &[
                Condition(|cx| !re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
                PrintMap(&[(1, "Horizontal (normal)"), (2, "Rotate 180"), (6, "Rotate 90 CW"), (8, "Rotate 270 CW")]),
            ]),
        ]),
        tag(47, "FocusPosition2", &[Condition(|cx| {
            !re!("^NEX-(3|5|5C)|DSLR-(A450|A500|A550)").is_match(cx.model())
        })]),
        tag(48, "FlashAction", &[
            Condition(|cx| !re!("^NEX-(3|5|5C)|DSLR-(A450|A500|A550)").is_match(cx.model())),
            PrintMap(&[(0, "Did not fire"), (1, "Fired")]),
        ]),
        tag(50, "FocusMode2", &[
            Condition(|cx| !re!("^NEX-(3|5|5C)|DSLR-(A450|A500|A550)").is_match(cx.model())),
            PrintMap(&[(0, "AF"), (1, "MF")]),
        ]),
        tag(119, "FlashAction2", &[
            Condition(|cx| re!("^DSLR-(A450|A500|A550)").is_match(cx.model())),
            PrintMap(&[
                (0, "Did not fire"),
                (2, "External Flash fired (2)"),
                (3, "Built-in Flash fired"),
                (4, "External Flash fired (4)"),
            ]),
        ]),
        tag(120, "FlashActionExternal", &[
            Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
            PrintMap(&[(121, "Fired"), (122, "Fired"), (136, "Did not fire")]),
        ]),
        tag(124, "FlashActionExternal", &[
            Condition(|cx| !re!("^NEX-(3|5|5C)|DSLR-(A450|A500|A550)").is_match(cx.model())),
            PrintMap(&[(136, "Did not fire"), (167, "Fired"), (182, "Fired, HSS")]),
        ]),
        tag(130, "FlashStatus", &[
            Condition(|cx| re!("^NEX-(3|5|5C)").is_match(cx.model())),
            PrintMap(&[(0, "None"), (2, "External")]),
        ]),
        tag(134, "FlashStatus", &[
            Condition(|cx| !re!("^NEX-(3|5|5C)|DSLR-(A450|A500|A550)").is_match(cx.model())),
            PrintMap(&[(0, "None"), (1, "Built-in"), (2, "External")]),
        ]),
    ],
    ..TableDef::binary_rw("Sony::MoreSettings")
};

/// Extract information from "SONY PIC\0" maker notes.
pub static PIC: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_sony_pic),
    tags: &[
        key("BC:", "Barcode", &[
            Condition(|cx| !cx.value_of("Barcode").truthy()),
            ValueConv(|v, _| re!("IP1.*").replace(v, "")),
        ]),
        key(
            "BarCode:",
            "Barcode",
            &[ValueConv(|v, _| if v.len() > 12 { v.substr(0, 12) } else { v.clone() })],
        ),
        key("Capt:", "SensorTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        key("FWVer:", "FirmwareVersion", &[]),
        key("IFD", "PIC_IFD", &[SubTable(&MAIN)]),
        key("Temp:", "CameraTemperature", &[
            RawConv(|v, _| when(re!(r"^-?\d+").is_match(v), v)),
            PrintConv(|v, _| cat![v, " C"]),
        ]),
        key("Temp:Clbt:", "BoardTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        key("TextInfo1", "", &[Binary]),
        key("TextInfo2", "", &[Binary]),
        key("VR Enable C:", "VibrationReduction", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        key("barcode:", "Barcode", &[]),
    ],
    ..TableDef::new("Sony::PIC")
};

/// Tags found in DSC-F1 PMP header.
pub static PMP: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    first_entry: Some(0),
    tags: &[
        tag(8, "JpgFromRawStart", &[Format("int32u")]),
        tag(12, "JpgFromRawLength", &[Format("int32u")]),
        tag(22, "SonyImageWidth", &[Format("int16u")]),
        tag(24, "SonyImageHeight", &[Format("int16u")]),
        tag(27, "Orientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 270 CW"),
            (2, "Rotate 180"),
            (3, "Rotate 90 CW"),
        ])]),
        tag(29, "ImageQuality", &[PrintMap(&[(8, "Snap Shot"), (23, "Standard"), (51, "Fine")])]),
        tag(52, "Comment", &[Format("string[19]")]),
        tag(76, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Format("int8u[6]"),
            ValueConv(|v, _| {
                let mut a = v.words();
                a[0] = &a[0] + (if a[0] < 70 { 2000 } else { 1900 });
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", a)
            }),
            PrintConv(print_date),
        ]),
        tag(84, "ModifyDate", &[
            Group2("Time"),
            Format("int8u[6]"),
            ValueConv(|v, _| {
                let mut a = v.words();
                a[0] = &a[0] + (if a[0] < 70 { 2000 } else { 1900 });
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", a)
            }),
            PrintConv(print_date),
        ]),
        tag(102, "ExposureTime", &[
            Format("int16s"),
            RawConv(|v, _| unless(v <= 0, v)),
            ValueConv(|v, _| pow(2, -v / 100)),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(106, "FNumber", &[Format("int16s"), RawConv(|v, _| unless(v <= 0, v)), ValueConv(|v, _| v / 100)]),
        tag(108, "ExposureCompensation", &[
            Format("int16s"),
            RawConv(|v, _| unless(v == -1 || v == -32768, v)),
            ValueConv(|v, _| v / 100),
        ]),
        tag(112, "FocalLength", &[
            Group2("Camera"),
            Format("int16s"),
            RawConv(|v, _| unless(v <= 0, v)),
            ValueConv(|v, _| v / 100),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
        ]),
        tag(118, "Flash", &[Group2("Camera"), PrintMap(&[(0, "No Flash"), (1, "Fired")])]),
    ],
    ..TableDef::binary("Sony::PMP")
};

/// Panorama info for cameras such as the HX1, HX5, TX7.
pub static PANORAMA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(1, "PanoramaFullWidth", &[]),
        tag(2, "PanoramaFullHeight", &[]),
        tag(3, "PanoramaDirection", &[PrintMap(&[(0, "Left or Up"), (1, "Right or Down")])]),
        tag(4, "PanoramaCropLeft", &[]),
        tag(5, "PanoramaCropTop", &[]),
        tag(6, "PanoramaCropRight", &[]),
        tag(7, "PanoramaCropBottom", &[]),
        tag(8, "PanoramaFrameWidth", &[]),
        tag(9, "PanoramaFrameHeight", &[]),
        tag(10, "PanoramaSourceWidth", &[]),
        tag(11, "PanoramaSourceHeight", &[]),
    ],
    ..TableDef::binary_rw("Sony::Panorama")
};

pub static SR2_DATA_IFD: TableDef = TableDef {
    groups: ["MakerNotes", "SR2DataIFD", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    more: &[("SET_GROUP1", Data::Int(1))],
    tags: &[tag(0x7770, "ColorMode", &[Priority(0)])],
    ..TableDef::new("Sony::SR2DataIFD")
};

/// Tag table for Sony RAW 2 Format Private IFD.
pub static SR2_PRIVATE: TableDef = TableDef {
    groups: ["MakerNotes", "SR2", "Camera"],
    process: Some(process_sr2),
    write: Some(write_sr2),
    tags: &[
        tag(0x7200, "SR2SubIFDOffset", &[
            DataMember("SR2SubIFDOffset"),
            RawConv(|v, cx| cx.keep("SR2SubIFDOffset", v)),
        ]),
        tag(0x7201, "SR2SubIFDLength", &[
            DataMember("SR2SubIFDLength"),
            RawConv(|v, cx| cx.keep("SR2SubIFDLength", v)),
        ]),
        tag(0x7221, "SR2SubIFDKey", &[
            Format("int32u"),
            DataMember("SR2SubIFDKey"),
            RawConv(|v, cx| cx.keep("SR2SubIFDKey", v)),
            PrintConv(|v, _| sprintf!("0x%.8x", v)),
        ]),
        tag(0x7240, "IDC_IFD", &[
            DataCondition(|cx| !cx.data.starts_with("\0\0\0\0")),
            Group1("SonyIDC"),
            SubDirectory(&SubDir {
                dir_name: "SonyIDC",
                start: Some(Start::Offset(0)),
                ..SubDir::of(&sony_idc::MAIN)
            }),
            SubIfd(1),
        ]),
        tag(0x7241, "IDC2_IFD", &[
            DataCondition(|cx| !cx.data.starts_with("\0\0\0\0")),
            Group1("SonyIDC"),
            SubDirectory(&SubDir {
                dir_name: "SonyIDC2",
                start: Some(Start::Offset(0)),
                base: Some(Base::Start(0)),
                max_subdirs: Some(20),
                more: &[("RelativeBase", Data::Int(1))],
                ..SubDir::of(&sony_idc::MAIN)
            }),
            SubIfd(1),
        ]),
        tag(0x7250, "MRWInfo", &[DataCondition(|cx| !cx.data.starts_with("\0\0\0\0")), SubTable(&minolta_raw::MAIN)]),
    ],
    ..TableDef::new("Sony::SR2Private")
};

pub static SR2_SUB_IFD: TableDef = TableDef {
    groups: ["MakerNotes", "SR2SubIFD", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    write_group: "SR2SubIFD",
    more: &[("PERMANENT", Data::Int(1)), ("SET_GROUP1", Data::Int(1))],
    tags: &[
        tag(0x7300, "BlackLevel", &[Protected(1), Count(4), Writable("int16u")]),
        tag(0x7302, "WB_GRBGLevelsAuto", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7303, "WB_GRBGLevels", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7310, "BlackLevel", &[Protected(1), Count(4), Writable("int16u")]),
        tag(0x7312, "WB_RGGBLevelsAuto", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7313, "WB_RGGBLevels", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7480, "WB_RGBLevelsDaylight", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7481, "WB_RGBLevelsCloudy", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7482, "WB_RGBLevelsTungsten", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7483, "WB_RGBLevelsFlash", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7484, "WB_RGBLevels4500K", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x7486, "WB_RGBLevelsFluorescent", &[Protected(1), Count(4), Writable("int16s")]),
        tag(0x74a0, "MaxApertureAtMaxFocal", &[]),
        tag(0x74a1, "MaxApertureAtMinFocal", &[]),
        tag(0x74a2, "MaxFocalLength", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(0x74a3, "MinFocalLength", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(0x74c0, "SR2DataIFD", &[
            Group1("SR2DataIFD"),
            SubDirectory(&SubDir {
                start: Some(Start::Offset(0)),
                max_subdirs: Some(20),
                ..SubDir::of(&SR2_DATA_IFD)
            }),
            SubIfd(1),
        ]),
        tag(0x7800, "ColorMatrix", &[]),
        tag(0x7820, "WB_RGBLevelsDaylight", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7821, "WB_RGBLevelsCloudy", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7822, "WB_RGBLevelsTungsten", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7823, "WB_RGBLevelsFlash", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7824, "WB_RGBLevels4500K", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7825, "WB_RGBLevelsShade", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7826, "WB_RGBLevelsFluorescent", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7827, "WB_RGBLevelsFluorescentP1", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7828, "WB_RGBLevelsFluorescentP2", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x7829, "WB_RGBLevelsFluorescentM1", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x782a, "WB_RGBLevels8500K", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x782b, "WB_RGBLevels6000K", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x782c, "WB_RGBLevels3200K", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x782d, "WB_RGBLevels2500K", &[Protected(1), Count(3), Writable("int16s")]),
        tag(0x787f, "WhiteLevel", &[Protected(1), Count(3), Writable("int16u")]),
        tag(0x797d, "VignettingCorrParams", &[]),
        tag(0x7980, "ChromaticAberrationCorrParams", &[]),
        tag(0x7982, "DistortionCorrParams", &[]),
    ],
    ..TableDef::new("Sony::SR2SubIFD")
};

/// Tag table for SRF0 IFD.
pub static SRF: TableDef = TableDef {
    groups: ["MakerNotes", "SRF#", "Camera"],
    process: Some(process_srf),
    tags: &[
        tag(0x0000, "SRF2Key", &[RawConv(|v, cx| cx.keep("SRF2Key", v))]),
        tag(0x0001, "DataKey", &[RawConv(|v, cx| cx.keep("SRFDataKey", v))]),
    ],
    ..TableDef::new("Sony::SRF")
};

/// Tag table for Sony RAW Format.
pub static SRF2: TableDef = TableDef {
    groups: ["MakerNotes", "SRF#", "Camera"],
    process: Some(process_srf),
    tags: &[
        tag(0x0002, "SRF6Offset", &[]),
        tag(0x0003, "SRFDataOffset", &[Unknown]),
        tag(0x0004, "RawDataOffset", &[]),
        tag(0x0005, "RawDataLength", &[]),
        tag(0x0043, "MaxApertureAtMaxFocal", &[]),
        tag(0x0044, "MaxApertureAtMinFocal", &[]),
        tag(0x0045, "MinFocalLength", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(0x0046, "MaxFocalLength", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(0x00c0, "WBRedDaylight", &[]),
        tag(0x00c1, "WBGreenDaylight", &[]),
        tag(0x00c2, "WBBlueDaylight", &[]),
        tag(0x00c3, "WBRedCloudy", &[]),
        tag(0x00c4, "WBGreenCloudy", &[]),
        tag(0x00c5, "WBBlueCloudy", &[]),
        tag(0x00c6, "WBRedFluorescent", &[]),
        tag(0x00c7, "WBGreenFluorescent", &[]),
        tag(0x00c8, "WBBlueFluorescent", &[]),
        tag(0x00c9, "WBRedTungsten", &[]),
        tag(0x00ca, "WBGreenTungsten", &[]),
        tag(0x00cb, "WBBlueTungsten", &[]),
        tag(0x00cc, "WBRedFlash", &[]),
        tag(0x00cd, "WBGreenFlash", &[]),
        tag(0x00ce, "WBBlueFlash", &[]),
        tag(0x00d0, "WBRedAsShot", &[]),
        tag(0x00d1, "WBGreenAsShot", &[]),
        tag(0x00d2, "WBBlueAsShot", &[]),
    ],
    ..TableDef::new("Sony::SRF2")
};

/// Shot information.
pub static SHOT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(2), id(48), id(50), id(52)],
    is_sub_dir: &[id(72), id(94)],
    tags: &[
        tag(2, "FaceInfoOffset", &[
            Format("int16u"),
            NotWritable,
            DataMember("FaceInfoOffset"),
            RawConv(|v, cx| cx.keep("FaceInfoOffset", v)),
        ]),
        tag(6, "SonyDateTime", &[
            Group2("Time"),
            Format("string[20]"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(26, "SonyImageHeight", &[Format("int16u")]),
        tag(28, "SonyImageWidth", &[Format("int16u")]),
        tag(48, "FacesDetected", &[
            Format("int16u"),
            DataMember("FacesDetected"),
            RawConv(|v, cx| cx.keep("FacesDetected", v)),
        ]),
        tag(50, "FaceInfoLength", &[
            Format("int16u"),
            NotWritable,
            DataMember("FaceInfoLength"),
            RawConv(|v, cx| cx.keep("FaceInfoLength", v)),
        ]),
        tag(52, "MetaVersion", &[
            Format("string[16]"),
            DataMember("MetaVersion"),
            RawConv(|v, cx| cx.keep("MetaVersion", v)),
        ]),
        tag(72, "FaceInfo1", &[
            Condition(|cx| {
                cx.get("FacesDetected").truthy()
                    && cx.get("FaceInfoOffset") == 0x48
                    && cx.get("FaceInfoLength") == 0x20
            }),
            SubTable(&FACE_INFO1),
        ]),
        tag(94, "FaceInfo2", &[
            Condition(|cx| {
                cx.get("FacesDetected").truthy()
                    && cx.get("FaceInfoOffset") == 0x5e
                    && cx.get("FaceInfoLength") == 0x25
            }),
            SubTable(&FACE_INFO2),
        ]),
    ],
    ..TableDef::binary_rw("Sony::ShotInfo")
};

pub static RELEASE_MODE2010: Names = &[
    (0, "Normal"),
    (1, "Continuous"),
    (2, "Bracketing"),
    (4, "Continuous - Burst"),
    (5, "Continuous - Speed/Advance Priority"),
    (6, "Normal - Self-timer"),
    (9, "Single Burst Shooting"),
];

pub static RELEASE_MODE2: Names = &[
    (0, "Normal"),
    (1, "Continuous"),
    (2, "Continuous - Exposure Bracketing"),
    (3, "DRO or White Balance Bracketing"),
    (5, "Continuous - Burst"),
    (6, "Single Frame - Capture During Movie"),
    (7, "Continuous - Sweep Panorama"),
    (8, "Continuous - Anti-Motion Blur, Hand-held Twilight"),
    (9, "Continuous - HDR"),
    (10, "Continuous - Background defocus"),
    (13, "Continuous - 3D Sweep Panorama"),
    (15, "Continuous - High Resolution Sweep Panorama"),
    (16, "Continuous - 3D Image"),
    (17, "Continuous - Burst 2"),
    (18, "Normal - iAuto+"),
    (19, "Continuous - Speed/Advance Priority"),
    (20, "Continuous - Multi Frame NR"),
    (23, "Single-frame - Exposure Bracketing"),
    (26, "Continuous Low"),
    (27, "Continuous - High Sensitivity"),
    (28, "Smile Shutter"),
    (29, "Continuous - Tele-zoom Advance Priority"),
    (146, "Single Frame - Movie Capture"),
];

pub static SELF_TIMER2010: Names = &[(0, "Off"), (1, "Self-timer 10 s"), (2, "Self-timer 2 s")];

pub static FLASH_MODE2010: Names = &[
    (0, "Autoflash"),
    (1, "Fill-flash"),
    (2, "Flash Off"),
    (3, "Slow Sync"),
    (4, "Rear Sync"),
    (6, "Wireless"),
];

pub static DYNAMIC_RANGE_OPTIMIZER2010: Names = &[
    (0, "Off"),
    (1, "Auto"),
    (3, "Lv1"),
    (4, "Lv2"),
    (5, "Lv3"),
    (6, "Lv4"),
    (7, "Lv5"),
    (8, "n/a"),
];

pub static HDR2010: Names = &[
    (0, "Off"),
    (1, "HDR Auto"),
    (3, "HDR 1 EV"),
    (5, "HDR 2 EV"),
    (7, "HDR 3 EV"),
    (9, "HDR 4 EV"),
    (11, "HDR 5 EV"),
    (13, "HDR 6 EV"),
];

pub static PICTURE_PROFILE2010: Names = &[
    (0, "Gamma Still - Standard/Neutral (PP2)"),
    (1, "Gamma Still - Portrait"),
    (3, "Gamma Still - Night View/Portrait"),
    (4, "Gamma Still - B&W/Sepia"),
    (5, "Gamma Still - Clear"),
    (6, "Gamma Still - Deep"),
    (7, "Gamma Still - Light"),
    (8, "Gamma Still - Vivid"),
    (9, "Gamma Still - Real"),
    (10, "Gamma Movie (PP1)"),
    (22, "Gamma ITU709 (PP3 or PP4)"),
    (24, "Gamma Cine1 (PP5)"),
    (25, "Gamma Cine2 (PP6)"),
    (26, "Gamma Cine3"),
    (27, "Gamma Cine4"),
    (28, "Gamma S-Log2 (PP7)"),
    (29, "Gamma ITU709 (800%)"),
    (31, "Gamma S-Log3 (PP8 or PP9)"),
    (33, "Gamma HLG2 (PP10)"),
    (34, "Gamma HLG3"),
    (36, "Off"),
    (37, "FL"),
    (38, "VV2"),
    (39, "IN"),
    (40, "SH"),
    (48, "FL2"),
    (49, "FL3"),
];

pub static PICTURE_EFFECT2010: Names = &[
    (0, "Off"),
    (1, "Toy Camera"),
    (2, "Pop Color"),
    (3, "Posterization"),
    (4, "Retro Photo"),
    (5, "Soft High Key"),
    (6, "Partial Color"),
    (7, "High Contrast Monochrome"),
    (8, "Soft Focus"),
    (9, "HDR Painting"),
    (10, "Rich-tone Monochrome"),
    (11, "Miniature"),
    (12, "Water Color"),
    (13, "Illustration"),
];

pub static QUALITY2010: Names = &[(0, "JPEG"), (1, "RAW"), (2, "RAW + JPEG")];

pub static METERING_MODE2010: Names = &[
    (0, "Multi-segment"),
    (2, "Center-weighted average"),
    (3, "Spot"),
    (4, "Average"),
    (5, "Highlight"),
];

pub static TAG2010A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(0x04b0)],
    tags: &[
        tag(0x04b0, "MeterInfo", &[Unknown, Format("int32u[486]"), SubTable(&METER_INFO)]),
        tag(0x1128, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x112c, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x1134, "SelfTimer", &[PrintMap(SELF_TIMER2010)]),
        tag(0x1138, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x113e, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1140, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x1144, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x1148, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x114c, "ExposureCompensation", &[
            Format("int16s"),
            ValueConv(|v, _| -v / 256),
            ValueConvInv(|v, _| -v * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x115e, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x115f, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x1163, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x1170, "Quality2", &[PrintMap(QUALITY2010)]),
        tag(0x1174, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x1175, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x117c, "WB_RGBLevels", &[Format("int16u[3]")]),
    ],
    ..TableDef::new("Sony::Tag2010a")
};

pub static TAG2010B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(0x04b4)],
    tags: &[
        tag(0x0000, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0004, "SequenceFileNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0008, "ReleaseMode2", &[Format("int32u"), PrintMap(RELEASE_MODE2)]),
        tag(0x01b6, "SonyDateTime", &[
            Group2("Time"),
            Format("undef[7]"),
            Shift("Time"),
            ValueConv(sony_date_time_value),
            ValueConvInv(sony_date_time_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0x0324, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x04b4, "MeterInfo", &[Unknown, Format("int32u[486]"), SubTable(&METER_INFO)]),
        tag(0x1128, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x112c, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x1134, "SelfTimer", &[PrintMap(SELF_TIMER2010)]),
        tag(0x1138, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x113e, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1140, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x1144, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x1148, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x114c, "ExposureCompensation", &[
            Format("int16s"),
            ValueConv(|v, _| -v / 256),
            ValueConvInv(|v, _| -v * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1162, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x1163, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x1167, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x1174, "Quality2", &[PrintMap(QUALITY2010)]),
        tag(0x1178, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x1179, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x1180, "WB_RGBLevels", &[Format("int16u[3]")]),
        tag(0x1218, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1a23, "DistortionCorrParams", &[Format("int16s[16]")]),
    ],
    ..TableDef::new("Sony::Tag2010b")
};

pub static TAG2010C: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(0x0490)],
    tags: &[
        tag(0x0000, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0004, "SequenceFileNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0008, "ReleaseMode2", &[Format("int32u"), PrintMap(RELEASE_MODE2)]),
        tag(0x0200, "DigitalZoomRatio", &[Priority(0), ValueConv(|v, _| v / 16), ValueConvInv(|v, _| v * 16)]),
        tag(0x0210, "SonyDateTime", &[
            Group2("Time"),
            Format("undef[7]"),
            Shift("Time"),
            ValueConv(sony_date_time_value),
            ValueConvInv(sony_date_time_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0x0300, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x0490, "MeterInfo", &[Unknown, Format("int32u[486]"), SubTable(&METER_INFO)]),
        tag(0x1104, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x1108, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x1110, "SelfTimer", &[PrintMap(SELF_TIMER2010)]),
        tag(0x1114, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x111a, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x111c, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x1120, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x1124, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x1128, "ExposureCompensation", &[
            Format("int16s"),
            ValueConv(|v, _| -v / 256),
            ValueConvInv(|v, _| -v * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x113e, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x113f, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x1143, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x1150, "Quality2", &[PrintMap(QUALITY2010)]),
        tag(0x1154, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x1155, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x115c, "WB_RGBLevels", &[Format("int16u[3]")]),
        tag(0x11f4, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::new("Sony::Tag2010c")
};

pub static TAG2010D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(0x050c)],
    tags: &[
        tag(0x0000, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0004, "SequenceFileNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0008, "ReleaseMode2", &[Format("int32u"), PrintMap(RELEASE_MODE2)]),
        tag(0x01fe, "SonyDateTime", &[
            Group2("Time"),
            Format("undef[7]"),
            Shift("Time"),
            ValueConv(sony_date_time_value),
            ValueConvInv(sony_date_time_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0x037c, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x050c, "MeterInfo", &[Unknown, Format("int32u[486]"), SubTable(&METER_INFO)]),
        tag(0x1180, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x1184, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x118c, "SelfTimer", &[PrintMap(SELF_TIMER2010)]),
        tag(0x1190, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x1196, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1198, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x119c, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x11a0, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x11ba, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x11bb, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x11bf, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x11d0, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x11d1, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x11d8, "WB_RGBLevels", &[Format("int16u[3]")]),
        tag(0x1270, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::new("Sony::Tag2010d")
};

pub static TAG2010E: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0x1892)],
    is_sub_dir: &[id(0x04b8)],
    tags: &[
        tag(0x0000, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0004, "SequenceFileNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0008, "ReleaseMode2", &[Format("int32u"), PrintMap(RELEASE_MODE2)]),
        tag(0x021c, "DigitalZoomRatio", &[Priority(0), ValueConv(|v, _| v / 16), ValueConvInv(|v, _| v * 16)]),
        tag(0x022c, "SonyDateTime", &[
            Group2("Time"),
            Format("undef[7]"),
            Shift("Time"),
            ValueConv(sony_date_time_value),
            ValueConvInv(sony_date_time_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0x0328, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x04b8, "MeterInfo", &[Unknown, Format("int32u[486]"), SubTable(&METER_INFO)]),
        tag(0x115c, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x1160, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x1168, "SelfTimer", &[PrintMap(SELF_TIMER2010)]),
        tag(0x116c, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x1172, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1174, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x1178, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x117c, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x1180, "ExposureCompensation", &[
            Format("int16s"),
            ValueConv(|v, _| -v / 256),
            ValueConvInv(|v, _| -v * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1196, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x1197, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x119b, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x11a8, "Quality2", &[PrintMap(QUALITY2010)]),
        tag(0x11ac, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x11ad, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x11b4, "WB_RGBLevels", &[Format("int16u[3]")]),
        tag(0x1254, "SonyISO", &[
            Condition(|cx| {
                re!(r"^(SLT-(A99|A99V)|NEX-(5R|5T|6|VG900|VG30E)|DSC-RX100|Stellar|HV)\b").is_match(cx.model())
            }),
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1258, "SonyISO", &[
            Condition(|cx| re!(r"^(DSC-(RX1|RX1R))\b").is_match(cx.model())),
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1278, "FocalLength", &[
            Condition(focal_length_condition),
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x127a, "MinFocalLength", &[
            Condition(focal_length_condition),
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x127c, "MaxFocalLength", &[
            Condition(focal_length_condition),
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x1280, "SonyISO", &[
            Condition(focal_length_condition),
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1870, "DistortionCorrParams", &[
            Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model())),
            Format("int16s[16]"),
        ]),
        tag(0x1891, "LensFormat", &[
            Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model())),
            PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")]),
        ]),
        tag(0x1892, "LensMount", &[
            DataMember("LensMount"),
            RawConv(|v, cx| {
                cx.set("LensMount", v);
                unless(re!("^(DSC-|Stellar)").is_match(cx.model()), v)
            }),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x1893, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x1896, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Priority(0),
            Format("int16u"),
            ValueConvInv(|v, _| if v & 0xff00 == 0x8000 { 0.into() } else { int(v) }),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x1898, "DistortionCorrParamsPresent", &[
            Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model())),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        tag(0x1899, "DistortionCorrParamsNumber", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(11, "11 (APS-C)"), (16, "16 (Full-frame)")]),
        ]),
        tag(0x192c, "AspectRatio", &[
            Condition(|cx| !re!(r"^(DSC-RX100|Stellar)\b").is_match(cx.model())),
            PrintMap(&[(0, "16:9"), (1, "4:3"), (2, "3:2"), (3, "1:1"), (5, "Panorama")]),
        ]),
        tag(0x1a88, "AspectRatio", &[
            Condition(|cx| re!(r"^(DSC-RX100|Stellar)\b").is_match(cx.model())),
            PrintMap(&[(0, "16:9"), (1, "4:3"), (2, "3:2"), (3, "1:1"), (5, "Panorama")]),
        ]),
    ],
    ..TableDef::new("Sony::Tag2010e")
};

pub static TAG2010F: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_sub_dir: &[id(0x01e0)],
    tags: &[
        tag(0x0004, "ReleaseMode2", &[Format("int32u"), PrintMap(RELEASE_MODE2)]),
        tag(0x0050, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x01e0, "MeterInfo", &[Unknown, Format("int32u[486]"), SubTable(&METER_INFO)]),
        tag(0x1014, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x1018, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x1020, "SelfTimer", &[PrintMap(SELF_TIMER2010)]),
        tag(0x1024, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x102a, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x102c, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x1030, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x1034, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x1038, "ExposureCompensation", &[
            Format("int16s"),
            ValueConv(|v, _| -v / 256),
            ValueConvInv(|v, _| -v * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x104e, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x104f, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x1053, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x1060, "Quality2", &[PrintMap(QUALITY2010)]),
        tag(0x1064, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x1065, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x106c, "WB_RGBLevels", &[Format("int16u[3]")]),
        tag(0x1134, "FocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x1136, "MinFocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x1138, "MaxFocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x113c, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x192c, "AspectRatio", &[PrintMap(&[(0, "16:9"), (1, "4:3"), (2, "3:2"), (3, "1:1"), (5, "Panorama")])]),
    ],
    ..TableDef::new("Sony::Tag2010f")
};

pub static TAG2010G: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0x18be)],
    is_sub_dir: &[id(0x0388)],
    tags: &[
        tag(0x0004, "ReleaseMode2", &[Format("int32u"), PrintMap(RELEASE_MODE2)]),
        tag(0x0050, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x020c, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x0210, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0218, "SelfTimer", &[PrintMap(SELF_TIMER2010)]),
        tag(0x021c, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x0222, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0224, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x0228, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x022c, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x0230, "ExposureCompensation", &[
            Format("int16s"),
            ValueConv(|v, _| -v / 256),
            ValueConvInv(|v, _| -v * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0246, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x0247, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x024b, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x0258, "Quality2", &[PrintMap(QUALITY2010)]),
        tag(0x025c, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x025d, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x0264, "WB_RGBLevels", &[Format("int16u[3]")]),
        tag(0x032c, "FocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x032e, "MinFocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x0330, "MaxFocalLength", &[
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x0344, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0388, "MeterInfo", &[Unknown, Format("int32u[486]"), SubTable(&METER_INFO)]),
        tag(0x189c, "DistortionCorrParams", &[Condition(|cx| !cx.model().starts_with("DSC-")), Format("int16s[16]")]),
        tag(0x18bd, "LensFormat", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")]),
        ]),
        tag(0x18be, "LensMount", &[
            DataMember("LensMount"),
            RawConv(lens_mount_raw),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x18bf, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x18c2, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Priority(0),
            Format("int16u"),
            ValueConvInv(|v, _| if v & 0xff00 == 0x8000 { 0.into() } else { int(v) }),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x18c4, "DistortionCorrParamsPresent", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        tag(0x18c5, "DistortionCorrParamsNumber", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(11, "11 (APS-C)"), (16, "16 (Full-frame)")]),
        ]),
        tag(0x1958, "AspectRatio", &[PrintMap(&[(0, "16:9"), (1, "4:3"), (2, "3:2"), (3, "1:1"), (5, "Panorama")])]),
    ],
    ..TableDef::new("Sony::Tag2010g")
};

pub static SELF_TIMER_B2010: Names = &[(0, "Off"), (1, "Self-timer 5 or 10 s"), (2, "Self-timer 2 s")];

pub static TAG2010H: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0x18ee)],
    is_sub_dir: &[id(0x0388), id(0x0398)],
    tags: &[
        tag(0x0004, "ReleaseMode2", &[Format("int32u"), PrintMap(RELEASE_MODE2)]),
        tag(0x0050, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x020c, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x0210, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0218, "SelfTimer", &[PrintMap(SELF_TIMER_B2010)]),
        tag(0x021c, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x0222, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0224, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x0228, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x022c, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x0230, "ExposureCompensation", &[
            Format("int16s"),
            ValueConv(|v, _| -v / 256),
            ValueConvInv(|v, _| -v * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0246, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x0247, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x024b, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x0258, "Quality2", &[PrintMap(QUALITY2010)]),
        tag(0x025c, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x025d, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x0264, "WB_RGBLevels", &[Format("int16u[3]")]),
        tag(0x032c, "FocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x032e, "MinFocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x0330, "MaxFocalLength", &[
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x0346, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0388, "MeterInfo", &[
            Condition(|cx| !re!("^(ILCA-99M2|ILCE-6500|DSC-(RX0|RX100M5))").is_match(cx.model())),
            Unknown,
            Format("int32u[486]"),
            SubTable(&METER_INFO),
        ]),
        tag(0x0398, "MeterInfo", &[
            Condition(|cx| re!("^(ILCA-99M2|ILCE-6500|DSC-(RX0|RX100M5))").is_match(cx.model())),
            Unknown,
            Format("int32u[486]"),
            SubTable(&METER_INFO),
        ]),
        tag(0x18cc, "DistortionCorrParams", &[Condition(|cx| !cx.model().starts_with("DSC-")), Format("int16s[16]")]),
        tag(0x18ed, "LensFormat", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")]),
        ]),
        tag(0x18ee, "LensMount", &[
            DataMember("LensMount"),
            RawConv(lens_mount_raw),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x18ef, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x18f2, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Priority(0),
            Format("int16u"),
            ValueConvInv(|v, _| if v & 0xff00 == 0x8000 { 0.into() } else { int(v) }),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x18f4, "DistortionCorrParamsPresent", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        tag(0x18f5, "DistortionCorrParamsNumber", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(11, "11 (APS-C)"), (16, "16 (Full-frame)")]),
        ]),
        tag(0x192c, "AspectRatio", &[PrintMap(&[(0, "16:9"), (1, "4:3"), (2, "3:2"), (3, "1:1"), (5, "Panorama")])]),
    ],
    ..TableDef::new("Sony::Tag2010h")
};

pub static TAG2010I: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0x17f2)],
    is_sub_dir: &[id(0x036d)],
    tags: &[
        tag(0x0004, "ReleaseMode2", &[Format("int32u"), PrintMap(RELEASE_MODE2)]),
        tag(0x004e, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x0204, "ReleaseMode3", &[PrintMap(RELEASE_MODE2010)]),
        tag(0x0208, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0210, "SelfTimer", &[PrintMap(SELF_TIMER_B2010)]),
        tag(0x0211, "FlashMode", &[PrintMap(FLASH_MODE2010)]),
        tag(0x0217, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0219, "BrightnessValue", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256 - 56.6),
            ValueConvInv(|v, _| (v + 56.6) * 256),
        ]),
        tag(0x021b, "DynamicRangeOptimizer", &[PrintMap(DYNAMIC_RANGE_OPTIMIZER2010)]),
        tag(0x021f, "HDRSetting", &[PrintMap(HDR2010)]),
        tag(0x0223, "ExposureCompensation", &[
            Format("int16s"),
            ValueConv(|v, _| -v / 256),
            ValueConvInv(|v, _| -v * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0237, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x0238, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x023c, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x0247, "Quality2", &[PrintMap(QUALITY2010)]),
        tag(0x024b, "MeteringMode", &[PrintMap(METERING_MODE2010)]),
        tag(0x024c, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x0252, "WB_RGBLevels", &[Format("int16u[3]")]),
        tag(0x030a, "FocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x030c, "MinFocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x030e, "MaxFocalLength", &[
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x0320, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x036d, "MeterInfo", &[Unknown, Format("undef[1620]"), SubTable(&METER_INFO9)]),
        tag(0x17d0, "DistortionCorrParams", &[Condition(|cx| !cx.model().starts_with("DSC-")), Format("int16s[16]")]),
        tag(0x17f1, "LensFormat", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")]),
        ]),
        tag(0x17f2, "LensMount", &[
            DataMember("LensMount"),
            RawConv(lens_mount_raw),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x17f3, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x17f6, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Priority(0),
            Format("int16u"),
            ValueConvInv(|v, _| if v & 0xff00 == 0x8000 { 0.into() } else { int(v) }),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x17f8, "DistortionCorrParamsPresent", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        tag(0x17f9, "DistortionCorrParamsNumber", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(11, "11 (APS-C)"), (16, "16 (Full-frame)")]),
        ]),
        tag(0x188c, "AspectRatio", &[PrintMap(&[(0, "16:9"), (1, "4:3"), (2, "3:2"), (3, "1:1"), (5, "Panorama")])]),
    ],
    ..TableDef::new("Sony::Tag2010i")
};

pub static TAG202A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(1)],
    tags: &[
        tag(1, "FocalPlaneAFPointsUsed", &[
            Format("int8u"),
            DataMember("Locations"),
            RawConv(|v, cx| cx.keep("Locations", v)),
        ]),
        tag(2, "FocalPlaneAFPointArea", &[Condition(|cx| cx.get("Locations") >= 1), Format("int16u[2]")]),
        tag(6, "FocalPlaneAFPointLocation1", &[Condition(|cx| cx.get("Locations") >= 1), Format("int16u[2]")]),
        tag(10, "FocalPlaneAFPointLocation2", &[Condition(|cx| cx.get("Locations") >= 2), Format("int16u[2]")]),
        tag(14, "FocalPlaneAFPointLocation3", &[Condition(|cx| cx.get("Locations") >= 3), Format("int16u[2]")]),
        tag(18, "FocalPlaneAFPointLocation4", &[Condition(|cx| cx.get("Locations") >= 4), Format("int16u[2]")]),
        tag(22, "FocalPlaneAFPointLocation5", &[Condition(|cx| cx.get("Locations") >= 5), Format("int16u[2]")]),
        tag(26, "FocalPlaneAFPointLocation6", &[Condition(|cx| cx.get("Locations") >= 6), Format("int16u[2]")]),
        tag(30, "FocalPlaneAFPointLocation7", &[Condition(|cx| cx.get("Locations") >= 7), Format("int16u[2]")]),
        tag(34, "FocalPlaneAFPointLocation8", &[Condition(|cx| cx.get("Locations") >= 8), Format("int16u[2]")]),
        tag(38, "FocalPlaneAFPointLocation9", &[Condition(|cx| cx.get("Locations") >= 9), Format("int16u[2]")]),
        tag(42, "FocalPlaneAFPointLocation10", &[Condition(|cx| cx.get("Locations") >= 10), Format("int16u[2]")]),
        tag(46, "FocalPlaneAFPointLocation11", &[Condition(|cx| cx.get("Locations") >= 11), Format("int16u[2]")]),
        tag(50, "FocalPlaneAFPointLocation12", &[Condition(|cx| cx.get("Locations") >= 12), Format("int16u[2]")]),
        tag(54, "FocalPlaneAFPointLocation13", &[Condition(|cx| cx.get("Locations") >= 13), Format("int16u[2]")]),
        tag(58, "FocalPlaneAFPointLocation14", &[Condition(|cx| cx.get("Locations") >= 14), Format("int16u[2]")]),
        tag(62, "FocalPlaneAFPointLocation15", &[Condition(|cx| cx.get("Locations") >= 15), Format("int16u[2]")]),
    ],
    ..TableDef::binary_rw("Sony::Tag202a")
};

pub static TAG900B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    tags: &[
        tag(0x0002, "FacesDetected", &[PrintMap(&[
            (0, "0"),
            (33, "5"),
            (57, "2"),
            (77, "4"),
            (93, "3"),
            (98, "1"),
            (115, "8"),
            (168, "6"),
            (241, "7"),
        ])]),
        tag(0x00bd, "FaceDetection", &[
            Condition(|cx| !re!("^DSLR-(A450|A500|A550)$").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (98, "On")]),
        ]),
    ],
    ..TableDef::new("Sony::Tag900b")
};

pub static TAG9050A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0031), id(0x0105)],
    tags: &[
        tag(0x0000, "SonyMaxAperture", &[
            Condition(|cx| !re!("^(NEX-|Lunar|ILCE-)").is_match(cx.model())),
            ValueConv(|v, _| pow(2, (v / 8 - 1.06) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0001, "SonyMinAperture", &[
            Condition(|cx| !re!("^(NEX-|Lunar|ILCE-)").is_match(cx.model())),
            ValueConv(|v, _| pow(2, (v / 8 - 1.06) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0020, "ShutterType", &[
            Format("int16u[3]"),
            PrintLookup(&Lookup {
                texts: &[("0 0 0", "Silent / Electronic (0 0 0)")],
                other: Some(|v, inverse, _| {
                    if inverse { re!(r"\((.*?)\)").find(v, 1) } else { cat!["Mechanical (", v, ")"] }
                }),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0031, "FlashStatus", &[
            RawConv(|v, cx| cx.keep("FlashFired", v)),
            PrintMap(&[
                (0, "No Flash present"),
                (2, "Flash Inhibited"),
                (64, "Built-in Flash present"),
                (65, "Built-in Flash Fired"),
                (66, "Built-in Flash Inhibited"),
                (128, "External Flash present"),
                (129, "External Flash Fired"),
            ]),
        ]),
        tag(0x0032, "ShutterCount", &[Format("int32u"), RawConv(|v, _| v & 0x00ffffff)]),
        tag(0x003a, "SonyExposureTime", &[
            Format("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(2, 16 - v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((16 - ln(v) / LN_2) * 256 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(0x003c, "SonyFNumber", &[
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x003f, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x004c, "ShutterCount2", &[
            Condition(|cx| {
                re!(r"^(ILCE-(7(R|S|M2)?|[56]000|5100|QX1))\b").is_match(cx.model())
                    && cx.get("FlashFired") & 0x01 != 1
            }),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(0x0051, "SonyDateTime2", &[
            Condition(|cx| re!(r"^(ILCE-(7(R|S|M2)?|[56]000|5100|QX1))\b").is_match(cx.model())),
            Group2("Time"),
            Format("undef[6]"),
            Shift("Time"),
            ValueConv(|v, _| {
                let v = unpack("C*", v);
                if !num_gt(&v[0], 0) {
                    return Undef;
                }
                sprintf!("20%.2d:%.2d:%.2d %.2d:%.2d:%.2d", v)
            }),
            ValueConvInv(|v, _| {
                let mut parts = re!(r"\d+").find_all(v);
                if parts.len() != 6 || num_lt(&parts[0], 2000) {
                    return Undef;
                }
                parts[0] = &parts[0] - 2000;
                pack!("C*", parts)
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0x0067, "ReleaseMode2", &[
            Condition(|cx| !re!("^(SLT-A(65|77)V?|Lunar|NEX-(5N|7|VG20E))").is_match(cx.model())),
            PrintMap(RELEASE_MODE2),
        ]),
        tag(0x007c, "InternalSerialNumber", &[
            Condition(|cx| !re!("^(Lunar|NEX-(5N|7|VG20E)|SLT-|HV|ILCA-)").is_match(cx.model())),
            Format("int8u[4]"),
            PrintConv(|v, _| unpack1("H*", pack!("C*", v.words()))),
        ]),
        tag(0x00f0, "InternalSerialNumber", &[
            Condition(|cx| re!("^(SLT-|HV|ILCA-)").is_match(cx.model())),
            Format("int8u[5]"),
            PrintConv(|v, _| unpack1("H*", pack!("C*", v.words()))),
            PrintConvInv(|v, _| unpack("C*", pack!("H*", v)).join(" ")),
        ]),
        tag(0x0105, "LensMount", &[
            DataMember("LensMount"),
            RawConv(|v, cx| cx.keep("LensMount", v)),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x0106, "LensFormat", &[PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")])]),
        tag(0x0107, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x0109, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Priority(0),
            Format("int16u"),
            ValueConvInv(|v, _| if v & 0xff00 == 0x8000 { 0.into() } else { int(v) }),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x010b, "DistortionCorrParamsPresent", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0114, "APS-CSizeCapture", &[
            Condition(|cx| re!("^(SLT-A99|HV|ILCE-7)").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x0115, "LensSpecFeatures", &[
            Condition(|cx| re!("^(SLT-A(37|57|65|77)V?|Lunar|NEX-(F3|5N|7|VG20E))").is_match(cx.model())),
            Format("undef[2]"),
            ValueConv(|v, _| unpack("H2H2", v).join(" ")),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() == 2 { pack!("CC", hex(&a[0]), hex(&a[1])) } else { Undef }
            }),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, true)),
        ]),
        tag(0x0116, "LensSpecFeatures", &[
            Condition(|cx| !re!("^(SLT-A(37|57|65|77)V?|Lunar|NEX-(F3|5N|7|VG20E))").is_match(cx.model())),
            Format("undef[2]"),
            ValueConv(|v, _| unpack("H2H2", v).join(" ")),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() == 2 { pack!("CC", hex(&a[0]), hex(&a[1])) } else { Undef }
            }),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, true)),
        ]),
        tag(0x01a0, "ShutterCount3", &[
            Condition(|cx| re!("^(ILCE-(5100|QX1)|ILCA-(68|77M2))").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| unless(v == 0, v)),
        ]),
        tag(0x01aa, "ShutterCount3", &[
            Condition(|cx| {
                re!(r"^(SLT-A(58|99V?)|HV|NEX-(3N|5R|5T|6|VG900|VG30E)|ILCE-([35]000|3500))\b").is_match(cx.model())
            }),
            Format("int32u"),
            RawConv(|v, _| unless(v == 0, v)),
        ]),
        tag(0x01bd, "ShutterCount3", &[
            Condition(|cx| re!("^(SLT-A(37|57|65|77)V?|Lunar|NEX-(F3|5N|7|VG20E))").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| unless(v == 0, v)),
        ]),
    ],
    ..TableDef::new("Sony::Tag9050a")
};

pub static TAG9050B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0039), id(0x0105)],
    tags: &[
        tag(0x0000, "SonyMaxAperture", &[
            Condition(|cx| re!("^(ILCA-)").is_match(cx.model())),
            ValueConv(|v, _| pow(2, (v / 8 - 1.06) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0001, "SonyMinAperture", &[
            Condition(|cx| re!("^(ILCA-)").is_match(cx.model())),
            ValueConv(|v, _| pow(2, (v / 8 - 1.06) / 2)),
            ValueConvInv(|v, _| int((ln(v) * 2 / LN_2 + 1) * 8 + 0.5)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0026, "ShutterType", &[
            Format("int16u[3]"),
            PrintLookup(&Lookup {
                texts: &[("0 0 0", "Silent / Electronic (0 0 0)")],
                other: Some(|v, inverse, _| {
                    if inverse { re!(r"\((.*?)\)").find(v, 1) } else { cat!["Mechanical (", v, ")"] }
                }),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0039, "FlashStatus", &[
            RawConv(|v, cx| cx.keep("FlashFired", v)),
            PrintMap(&[
                (0, "No Flash present"),
                (2, "Flash Inhibited"),
                (64, "Built-in Flash present"),
                (65, "Built-in Flash Fired"),
                (66, "Built-in Flash Inhibited"),
                (128, "External Flash present"),
                (129, "External Flash Fired"),
            ]),
        ]),
        tag(0x003a, "ShutterCount", &[Format("int32u"), RawConv(|v, _| v & 0x00ffffff)]),
        tag(0x0046, "SonyExposureTime", &[
            Format("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(2, 16 - v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((16 - ln(v) / LN_2) * 256 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(0x0048, "SonyFNumber", &[
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x004b, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0050, "ShutterCount2", &[
            Condition(|cx| {
                cx.get("FlashFired") & 0x01 != 1
                    && (re!("^(ILCE-(6100|6400|6600|7C|7RM4A?|9M2)|ZV-E10)").is_match(cx.model())
                        || re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software")))
            }),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(0x0052, "ShutterCount2", &[
            Condition(|cx| cx.get("FlashFired") & 0x01 != 1 && re!("^(ILCE-(7M3|7RM3A?))").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(0x0058, "ShutterCount2", &[
            Condition(|cx| {
                cx.get("FlashFired") & 0x01 != 1
                    && !re!("^(ILCA-99M2|ILCE-(6100|6400|6600|7C|7M3|7RM3A?|7RM4A?|9M2)|ZV-E10)").is_match(cx.model())
                    && !re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software"))
            }),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(0x0061, "SonyTimeMinSec", &[
            Condition(|cx| {
                !re!("^(ILCA-99M2|ILCE-(6100|6400|6600|7C|7M3|7RM3A?|7RM4A?|9|9M2)|ZV-E10)").is_match(cx.model())
            }),
            Format("undef[2]"),
            ValueConv(|v, _| {
                let v = unpack("C*", v);
                sprintf!("%.2d:%.2d", v)
            }),
        ]),
        tag(0x006b, "ReleaseMode2", &[
            Condition(|cx| {
                re!("^(ILCE-(6100|6400|6600|7C|7RM4A?|9M2)|ZV-E10)").is_match(cx.model())
                    || re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software"))
            }),
            PrintMap(RELEASE_MODE2),
        ]),
        tag(0x006d, "ReleaseMode2", &[
            Condition(|cx| re!("^(ILCE-(7M3|7RM3A?))").is_match(cx.model())),
            PrintMap(RELEASE_MODE2),
        ]),
        tag(0x0073, "ReleaseMode2", &[
            Condition(|cx| {
                !re!("^(ILCE-(6100|6400|6600|7C|7M3|7RM3A?|7RM4A?|9M2)|ZV-E10)").is_match(cx.model())
                    && !re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software"))
            }),
            PrintMap(RELEASE_MODE2),
        ]),
        tag(0x0088, "InternalSerialNumber", &[
            Format("int8u[6]"),
            PrintConv(|v, _| unpack1("H*", pack!("C*", v.words()))),
        ]),
        tag(0x0105, "LensMount", &[
            DataMember("LensMount"),
            RawConv(|v, cx| cx.keep("LensMount", v)),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x0106, "LensFormat", &[PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")])]),
        tag(0x0107, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x0109, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Priority(0),
            Format("int16u"),
            ValueConvInv(|v, _| if v & 0xff00 == 0x8000 { 0.into() } else { int(v) }),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x010b, "DistortionCorrParamsPresent", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0114, "APS-CSizeCapture", &[
            Condition(|cx| re!("^(ILCE-7|ILCE-9|ILCA-99)").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x0116, "LensSpecFeatures", &[
            Format("undef[2]"),
            ValueConv(|v, _| unpack("H2H2", v).join(" ")),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() == 2 { pack!("CC", hex(&a[0]), hex(&a[1])) } else { Undef }
            }),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, true)),
        ]),
        tag(0x019f, "ShutterCount3", &[
            Condition(|cx| {
                re!(r"^(ILCE-(6100A?|6400A?|6600|7C|7M3|7RM3A?|7RM4A?|9|9M2)|ZV-E10)\b").is_match(cx.model())
            }),
            Format("int32u"),
            RawConv(|v, _| unless(v == 0, v)),
        ]),
        tag(0x01cb, "ShutterCount3", &[
            Condition(|cx| re!("^(ILCE-(7RM2|7SM2))").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| unless(v == 0, v)),
        ]),
        tag(0x01cd, "ShutterCount3", &[
            Condition(|cx| re!("^(ILCE-(6300|6500)|ILCA-99M2)").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| unless(v == 0, v)),
        ]),
        tag(0x01eb, "APS-CSizeCapture", &[
            Condition(|cx| {
                re!("^ILCE-(7RM4A?|7C|9M2)").is_match(cx.model())
                    || re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software"))
            }),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x01ed, "LensSpecFeatures", &[
            Condition(|cx| {
                re!("^ILCE-(7RM4A?|7C|9M2)|ZV-E10").is_match(cx.model())
                    || re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software"))
            }),
            Priority(0),
            Format("undef[2]"),
            ValueConv(|v, _| unpack("H2H2", v).join(" ")),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() == 2 { pack!("CC", hex(&a[0]), hex(&a[1])) } else { Undef }
            }),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, true)),
        ]),
        tag(0x01ee, "APS-CSizeCapture", &[
            Condition(|cx| {
                re!(r"^(ILCE-(7M3|7RM3A?|9))\b").is_match(cx.model())
                    && !re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software"))
            }),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x01f0, "LensSpecFeatures", &[
            Condition(|cx| {
                re!(r"^(ILCE-(6100A?|6400A?|6600|7M3|7RM3A?|9))\b").is_match(cx.model())
                    && !re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software"))
            }),
            Priority(0),
            Format("undef[2]"),
            ValueConv(|v, _| unpack("H2H2", v).join(" ")),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() == 2 { pack!("CC", hex(&a[0]), hex(&a[1])) } else { Undef }
            }),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, true)),
        ]),
        tag(0x021a, "APS-CSizeCapture", &[
            Condition(|cx| re!("^(ILCE-(7RM2|7SM2))").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        choice(id(0x021c), &[
            info("LensSpecFeatures", &[
                Condition(|cx| re!("^(ILCE-(7RM2|7SM2))").is_match(cx.model())),
                Priority(0),
                Format("undef[2]"),
                ValueConv(|v, _| unpack("H2H2", v).join(" ")),
                ValueConvInv(|v, _| {
                    let a = v.words();
                    if a.len() == 2 { pack!("CC", hex(&a[0]), hex(&a[1])) } else { Undef }
                }),
                PrintConv(|v, _| print_lens_spec(v)),
                PrintConvInv(|v, _| print_inv_lens_spec(v, true)),
            ]),
            info("APS-CSizeCapture", &[
                Condition(|cx| re!("^(ILCA-99M2)").is_match(cx.model())),
                PrintMap(&[(0, "Off"), (1, "On")]),
            ]),
        ]),
        tag(0x021e, "LensSpecFeatures", &[
            Condition(|cx| re!("^(ILCE-(6300|6500)|ILCA-99M2)").is_match(cx.model())),
            Priority(0),
            Format("undef[2]"),
            ValueConv(|v, _| unpack("H2H2", v).join(" ")),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() == 2 { pack!("CC", hex(&a[0]), hex(&a[1])) } else { Undef }
            }),
            PrintConv(|v, _| print_lens_spec(v)),
            PrintConvInv(|v, _| print_inv_lens_spec(v, true)),
        ]),
    ],
    ..TableDef::new("Sony::Tag9050b")
};

pub static TAG9050C: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0039)],
    tags: &[
        tag(0x0026, "ShutterType", &[
            Format("int16u[3]"),
            PrintLookup(&Lookup {
                texts: &[("0 0 0", "Silent / Electronic (0 0 0)")],
                other: Some(|v, inverse, _| {
                    if inverse { re!(r"\((.*?)\)").find(v, 1) } else { cat!["Mechanical (", v, ")"] }
                }),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0039, "FlashStatus", &[
            RawConv(|v, cx| cx.keep("FlashFired", v)),
            PrintMap(&[
                (0, "No Flash present"),
                (2, "Flash Inhibited"),
                (64, "Built-in Flash present"),
                (65, "Built-in Flash Fired"),
                (66, "Built-in Flash Inhibited"),
                (128, "External Flash present"),
                (129, "External Flash Fired"),
            ]),
        ]),
        tag(0x003a, "ShutterCount", &[Format("int32u"), RawConv(|v, _| v & 0x00ffffff)]),
        tag(0x0046, "SonyExposureTime", &[
            Format("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(2, 16 - v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((16 - ln(v) / LN_2) * 256 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(0x0048, "SonyFNumber", &[
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x004b, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0050, "ShutterCount2", &[
            Condition(|cx| cx.get("FlashFired") & 0x01 != 1),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(0x0066, "SonyExposureTime", &[
            Format("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(2, 16 - v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((16 - ln(v) / LN_2) * 256 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(0x0068, "SonyFNumber", &[
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x006b, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0088, "InternalSerialNumber", &[
            Condition(|cx| re!("^(ILCE-(7M4|7RM5|7SM3)|ILME-FX3)").is_match(cx.model())),
            Format("int8u[6]"),
            PrintConv(|v, _| unpack1("H*", pack!("C*", v.words()))),
        ]),
        tag(0x008a, "InternalSerialNumber", &[
            Condition(|cx| re!("^(ILCE-1)").is_match(cx.model())),
            Format("int8u[6]"),
            PrintConv(|v, _| unpack1("H*", pack!("C*", v.words()))),
        ]),
    ],
    ..TableDef::new("Sony::Tag9050c")
};

pub static TAG9050D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0x000a, "ShutterCount", &[
            Condition(|cx| re!("^(ILCE-(1M2|6700|7CM2|7CR|7M5|7RM6)|ILME-FX2)").is_match(cx.model())),
            Format("int32u"),
            RawConv(|v, _| v & 0x00ffffff),
        ]),
        tag(0x001a, "SonyExposureTime", &[
            Format("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(2, 16 - v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((16 - ln(v) / LN_2) * 256 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(0x001c, "SonyFNumber", &[
            Condition(|cx| !re!("^(ILCE-(1M2|7M5|7RM6))").is_match(cx.model())),
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x001f, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0038, "InternalSerialNumber", &[
            Condition(|cx| !re!("^(ZV-E10M2)").is_match(cx.model())),
            Format("int8u[6]"),
            PrintConv(|v, _| unpack1("H*", pack!("C*", v.words()))),
        ]),
    ],
    ..TableDef::new("Sony::Tag9050d")
};

pub static TAG9400A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0x0008, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x000c, "SequenceFileNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0010, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0012, "DigitalZoom", &[
            Condition(|cx| {
                !re!(concat!(
                    "^(SLT-(A65|A77)V?|NEX-(5N|7|VG20E)|Lunar|DSC-(HX10V|HX20V|HX200V|TX20|TX55|TX300V|",
                    r"WX30|WX70))\b",
                )).is_match(cx.model())
            }),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        tag(0x001a, "ShotNumberSincePowerUp", &[Format("int32u")]),
        tag(0x0022, "SequenceLength", &[PrintMap(&[
            (0, "Continuous"),
            (1, "1 shot"),
            (2, "2 shots"),
            (3, "3 shots"),
            (4, "4 shots"),
            (5, "5 shots"),
            (6, "6 shots"),
            (10, "10 shots"),
            (100, "Continuous - iSweep Panorama"),
            (200, "Continuous - Sweep Panorama"),
        ])]),
        tag(0x0028, "CameraOrientation", &[PrintMap(&[
            (1, "Horizontal (normal)"),
            (3, "Rotate 180"),
            (6, "Rotate 90 CW"),
            (8, "Rotate 270 CW"),
        ])]),
        tag(0x0029, "Quality2", &[PrintMap(&[(0, "JPEG"), (1, "RAW"), (2, "RAW + JPEG"), (3, "JPEG + MPO")])]),
        tag(0x0044, "SonyImageHeight", &[
            Condition(|cx| re!("^(SLT-|HV|NEX-|Lunar|DSC-RX|Stellar)").is_match(cx.model())),
            Format("int16u"),
            PrintConv(|v, _| if v > 0 { 8 * v } else { "n.a.".into() }),
        ]),
        tag(0x0052, "ModelReleaseYear", &[
            Condition(|cx| re!("^(SLT-|HV|NEX-|Lunar|DSC-RX|Stellar)").is_match(cx.model())),
            Format("int8u"),
            PrintConv(|v, _| sprintf!("20%.2d", v)),
        ]),
    ],
    ..TableDef::new("Sony::Tag9400a")
};

pub static TAG9400B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0x0008, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x000c, "SequenceFileNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0010, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x0012, "DigitalZoom", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0016, "ShotNumberSincePowerUp", &[Format("int32u")]),
        tag(0x001e, "SequenceLength", &[PrintMap(&[
            (0, "Continuous"),
            (1, "1 shot"),
            (2, "2 shots"),
            (3, "3 shots"),
            (4, "4 shots"),
            (5, "5 shots"),
            (6, "6 shots"),
            (10, "10 shots"),
            (100, "Continuous - iSweep Panorama"),
            (200, "Continuous - Sweep Panorama"),
        ])]),
        tag(0x0024, "CameraOrientation", &[PrintMap(&[
            (1, "Horizontal (normal)"),
            (3, "Rotate 180"),
            (6, "Rotate 90 CW"),
            (8, "Rotate 270 CW"),
        ])]),
        tag(0x0025, "Quality2", &[PrintMap(&[(0, "JPEG"), (1, "RAW"), (2, "RAW + JPEG"), (3, "JPEG + MPO")])]),
        tag(0x003f, "SonyImageHeight", &[
            Format("int16u"),
            PrintConv(|v, _| if v > 0 { 8 * v } else { "n.a.".into() }),
        ]),
        tag(0x0046, "ModelReleaseYear", &[Format("int8u"), PrintConv(|v, _| sprintf!("20%.2d", v))]),
    ],
    ..TableDef::new("Sony::Tag9400b")
};

pub static TAG9400C: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x001e), id(0x0044)],
    tags: &[
        tag(0x0009, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x000a, "ShotNumberSincePowerUp", &[
            Condition(|cx| {
                re!(concat!(
                    "^(ILCA-(68|77M2|99M2)|ILCE-(5000|5100|6000|6300|6500|7|7M2|7R|7RM2|7S|7SM2|QX1)|",
                    "DSC-(HX350|HX400V|HX60V|HX80|HX90|HX90V|QX30|RX0|RX1RM2|RX10|RX10M2|RX10M3|RX100M3|",
                    r"RX100M4|RX100M5|WX220|WX350|WX500))\b",
                )).is_match(cx.model())
            }),
            Format("int32u"),
        ]),
        tag(0x0012, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0016, "SequenceLength", &[PrintMap(&[
            (0, "Continuous"),
            (1, "1 shot"),
            (2, "2 shots"),
            (3, "3 shots"),
            (4, "4 shots"),
            (5, "5 shots"),
            (6, "6 shots"),
            (7, "7 shots"),
            (9, "9 shots"),
            (10, "10 shots"),
            (12, "12 shots"),
            (16, "16 shots"),
            (100, "Continuous - iSweep Panorama"),
            (200, "Continuous - Sweep Panorama"),
        ])]),
        tag(0x001a, "SequenceFileNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x001e, "SequenceLength", &[
            Hook(|cx| {
                if re!("^(ILCE-(7M5|7RM6))").is_match(cx.model()) {
                    cx.var_size -= 1;
                }
            }),
            PrintMap(&[
                (0, "Continuous"),
                (1, "1 file"),
                (2, "2 files"),
                (3, "3 files"),
                (5, "5 files"),
                (7, "7 files"),
                (9, "9 files"),
                (10, "10 files"),
            ]),
        ]),
        tag(0x0029, "CameraOrientation", &[PrintMap(&[
            (1, "Horizontal (normal)"),
            (3, "Rotate 180"),
            (6, "Rotate 90 CW"),
            (8, "Rotate 270 CW"),
        ])]),
        choice(id(0x002a), &[
            info("Quality2", &[
                Condition(|cx| {
                    !re!(concat!(
                        "^(DSC-(RX1RM3|RX10M5)|ILCE-(1|1M2|6700|7CM2|7CR|7M4|7M5|7RM5|7RM6|7SM3|9M3)|ILME-(FX2|",
                        r"FX3A?|FX30)|ILX-LR1|ZV-(E1|E10M2))\b",
                    )).is_match(cx.model())
                }),
                PrintMap(&[(0, "JPEG"), (1, "RAW"), (2, "RAW + JPEG"), (3, "JPEG + MPO")]),
            ]),
            info("Quality2", &[PrintMap(&[
                (1, "JPEG"),
                (2, "RAW"),
                (3, "RAW + JPEG"),
                (4, "HEIF"),
                (6, "RAW + HEIF"),
            ])]),
        ]),
        tag(0x0044, "ShutterType", &[
            Condition(|cx| re!(r"^(ILCE-(1M2|7M5|7RM6))\b").is_match(cx.model())),
            DataMember("ShutterType7M5"),
            RawConv(|v, cx| cx.keep("ShutterType7M5", v)),
            PrintConv(|v, _| {
                if (v % 2).truthy() { cat!["Electronic (", v, ")"] } else { cat!["Mechanical (", v, ")"] }
            }),
        ]),
        tag(0x0053, "ModelReleaseYear", &[
            Condition(|cx| {
                !re!(concat!(
                    "^(DSC-(RX1RM3|RX10M5)|ILCE-(1|1M2|6700|7CM2|7CR|7M4|7M5|7RM5|7RM6|7SM3|9M3)|ILME-(FX2|",
                    r"FX3A?|FX30)|ZV-(E1|E10M2))\b",
                )).is_match(cx.model())
            }),
            Format("int8u"),
            PrintConv(|v, _| if v == 255 { "n/a".into() } else { sprintf!("20%.2d", v) }),
        ]),
        tag(0x0133, "ShutterType", &[
            Condition(|cx| {
                re!(r"^(DSC-(HX350|HX400V|HX60V|HX80|HX90|HX90V|QX30|RX10|RX10M2|RX10M3|RX100M3|RX100M4))\b").is_match(cx.model())
            }),
            PrintMap(&[(7, "Electronic"), (23, "Mechanical")]),
        ]),
        tag(0x0139, "ShutterType", &[
            Condition(|cx| {
                re!(r"^(DSC-(HX95|HX99|RX0|RX0M2|RX10M4|RX100M5|RX100M5A|RX100M6))\b").is_match(cx.model())
            }),
            PrintMap(&[(7, "Electronic"), (23, "Mechanical")]),
        ]),
        tag(0x013f, "ShutterType", &[
            Condition(|cx| re!(r"^(DSC-RX100M7A?|ZV-(1A?|1F|1M2))\b").is_match(cx.model())),
            PrintMap(&[(7, "Electronic"), (23, "Mechanical")]),
        ]),
    ],
    ..TableDef::new("Sony::Tag9400c")
};

pub static TAG9401: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0000)],
    is_sub_dir: &[
        id(0x03e2),
        id(0x03f4),
        id(0x044e),
        id(0x0453),
        id(0x0498),
        id(0x049d),
        id(0x049e),
        id(0x04a1),
        id(0x04a2),
        id(0x04ba),
        id(0x059d),
        id(0x0634),
        id(0x0636),
        id(0x064c),
        id(0x0653),
        id(0x0678),
        id(0x06b8),
        id(0x06de),
        id(0x06e7),
    ],
    tags: &[
        tag(0x0000, "Ver9401", &[
            Hidden,
            RawConv(|v, cx| {
                cx.set("Ver9401", v);
                unless(cx.option("Unknown") < 2, v)
            }),
        ]),
        tag(0x03e2, "ISOInfo", &[Condition(|cx| cx.get("Ver9401") == 181), Format("int8u[5]"), SubTable(&ISO_INFO)]),
        tag(0x03f4, "ISOInfo", &[
            Condition(|cx| re!("^(185|186|187)").is_match(cx.get("Ver9401"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x044e, "ISOInfo", &[
            Condition(|cx| re!("^(178|201)").is_match(cx.get("Ver9401"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x0453, "ISOInfo", &[Condition(|cx| cx.get("Ver9401") == 198), Format("int8u[5]"), SubTable(&ISO_INFO)]),
        tag(0x0498, "ISOInfo", &[Condition(|cx| cx.get("Ver9401") == 148), Format("int8u[5]"), SubTable(&ISO_INFO)]),
        tag(0x049d, "ISOInfo", &[
            Condition(|cx| cx.get("Ver9401") == 167 && !re!("^ILCE-7M4 (v2|v3)").is_match(cx.get("Software"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x049e, "ISOInfo", &[
            Condition(|cx| cx.get("Ver9401") == 167 && re!("^ILCE-7M4 (v2|v3)").is_match(cx.get("Software"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x04a1, "ISOInfo", &[
            Condition(|cx| {
                re!("^(160|164)").is_match(cx.get("Ver9401")) && !cx.get("Software").starts_with("ILCE-1 v2")
            }),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x04a2, "ISOInfo", &[
            Condition(|cx| {
                re!("^(152|154|155)").is_match(cx.get("Ver9401")) && !cx.model().starts_with("ZV-1M2")
                    || cx.get("Ver9401") == 164 && cx.get("Software").starts_with("ILCE-1 v2")
            }),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x04ba, "ISOInfo", &[
            Condition(|cx| cx.get("Ver9401") == 155 && cx.model().starts_with("ZV-1M2")),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x059d, "ISOInfo", &[
            Condition(|cx| re!("^(144|146)").is_match(cx.get("Ver9401"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x0634, "ISOInfo", &[Condition(|cx| cx.get("Ver9401") == 68), Format("int8u[5]"), SubTable(&ISO_INFO)]),
        tag(0x0636, "ISOInfo", &[
            Condition(|cx| re!("^(73|74)").is_match(cx.get("Ver9401"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x064c, "ISOInfo", &[Condition(|cx| cx.get("Ver9401") == 78), Format("int8u[5]"), SubTable(&ISO_INFO)]),
        tag(0x0653, "ISOInfo", &[Condition(|cx| cx.get("Ver9401") == 90), Format("int8u[5]"), SubTable(&ISO_INFO)]),
        tag(0x0678, "ISOInfo", &[
            Condition(|cx| re!("^(93|94)").is_match(cx.get("Ver9401"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x06b8, "ISOInfo", &[
            Condition(|cx| re!("^(100|103)").is_match(cx.get("Ver9401"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x06de, "ISOInfo", &[
            Condition(|cx| re!("^(124|125)").is_match(cx.get("Ver9401"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
        tag(0x06e7, "ISOInfo", &[
            Condition(|cx| re!("^(127|128|130)").is_match(cx.get("Ver9401"))),
            Format("int8u[5]"),
            SubTable(&ISO_INFO),
        ]),
    ],
    ..TableDef::new("Sony::Tag9401")
};

pub static TAG9402: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0x0002)],
    tags: &[
        tag(0x0002, "TempTest1", &[
            Hidden,
            DataMember("TempTest1"),
            RawConv(|v, cx| {
                cx.set("TempTest1", v);
                unless(cx.option("Unknown") < 2, v)
            }),
        ]),
        tag(0x0004, "AmbientTemperature", &[
            Condition(|cx| cx.get("TempTest1") == 255),
            Format("int8s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(0x0016, "FocusMode", &[
            Mask(0x7f),
            PrintMap(&[(0, "Manual"), (2, "AF-S"), (3, "AF-C"), (4, "AF-A"), (6, "DMF")]),
        ]),
        tag(0x0017, "AFAreaMode", &[PrintMap(&[
            (0, "Multi"),
            (1, "Center"),
            (2, "Spot"),
            (3, "Flexible Spot"),
            (10, "Selective (for Miniature effect)"),
            (11, "Zone"),
            (12, "Expanded Flexible Spot"),
            (13, "Custom AF Area"),
            (14, "Tracking"),
            (15, "Face Tracking"),
            (20, "Animal Eye Tracking"),
            (21, "Human Eye Tracking"),
            (255, "Manual"),
        ])]),
        tag(0x002d, "FocusPosition2", &[Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model()))]),
    ],
    ..TableDef::new("Sony::Tag9402")
};

pub static TAG9403: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0004)],
    tags: &[
        tag(0x0004, "TempTest2", &[
            Hidden,
            DataMember("TempTest2"),
            RawConv(|v, cx| {
                cx.set("TempTest2", v);
                unless(cx.option("Unknown") < 2, v)
            }),
        ]),
        tag(0x0005, "CameraTemperature", &[
            Condition(|cx| cx.get("TempTest2").truthy() && cx.get("TempTest2") < 100),
            Format("int8s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
    ],
    ..TableDef::new("Sony::Tag9403")
};

pub static TAG9404A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0x000b, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x000d, "IntelligentAuto", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0019, "LensZoomPosition", &[
            Condition(|cx| !cx.model().starts_with("SLT-")),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.0f%%", v / 10.24)),
            PrintConvInv(lens_zoom_position_print_inv),
        ]),
    ],
    ..TableDef::new("Sony::Tag9404a")
};

pub static TAG9404B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0x000c, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x000e, "IntelligentAuto", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x001e, "LensZoomPosition", &[
            Condition(|cx| !re!("^(SLT-|HV|ILCA-)").is_match(cx.model())),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.0f%%", v / 10.24)),
            PrintConvInv(lens_zoom_position_print_inv),
        ]),
        tag(0x0020, "FocusPosition2", &[Condition(|cx| re!("^(SLT-|HV|ILCA-)").is_match(cx.model()))]),
    ],
    ..TableDef::new("Sony::Tag9404b")
};

pub static TAG9404C: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0x000b, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x000d, "IntelligentAuto", &[PrintMap(&[(0, "Off"), (1, "On")])]),
    ],
    ..TableDef::new("Sony::Tag9404c")
};

pub static TAG9405A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0x0604)],
    tags: &[
        tag(0x0600, "DistortionCorrParamsPresent", &[
            Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model())),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        tag(0x0601, "DistortionCorrection", &[PrintMap(&[(0, "None"), (1, "Applied")])]),
        tag(0x0603, "LensFormat", &[
            Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model())),
            PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")]),
        ]),
        tag(0x0604, "LensMount", &[
            DataMember("LensMount"),
            RawConv(|v, cx| {
                cx.set("LensMount", v);
                unless(re!("^(DSC-|Stellar)").is_match(cx.model()), v)
            }),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x0605, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x0608, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x064a, "VignettingCorrParams", &[
            Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model())),
            Format("int16s[16]"),
        ]),
        tag(0x066a, "ChromaticAberrationCorrParams", &[
            Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x06ca, "DistortionCorrParams", &[
            Condition(|cx| !re!("^(DSC-|Stellar)").is_match(cx.model())),
            Format("int16s[16]"),
        ]),
    ],
    ..TableDef::new("Sony::Tag9405a")
};

/// Tag9405b.
pub static TAG9405B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    data_members: &[id(0x005e)],
    tags: &[
        tag(0x0004, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0006, "BaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x000a, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x000e, "SonyExposureTime2", &[
            Format("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(2, 16 - v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((16 - ln(v) / LN_2) * 256 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(0x0010, "ExposureTime", &[
            Format("rational32u"),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { v.clone() }),
        ]),
        tag(0x0014, "SonyFNumber", &[
            Condition(|cx| !re!("^(DSC-|ZV-)").is_match(cx.model())),
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0016, "SonyMaxApertureValue", &[
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0024, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x0034, "ReleaseMode2", &[PrintMap(RELEASE_MODE2)]),
        tag(0x003e, "SonyImageWidthMax", &[Format("int16u")]),
        tag(0x0040, "SonyImageHeightMax", &[Format("int16u")]),
        tag(0x0042, "HighISONoiseReduction", &[PrintMap(&[(0, "Off"), (1, "Low"), (2, "Normal"), (3, "High")])]),
        tag(0x0044, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0046, "PictureEffect2", &[PrintMap(PICTURE_EFFECT2010)]),
        tag(0x0048, "ExposureProgram", &[PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x004a, "CreativeStyle", &[PrintMap(&[
            (0, "Standard"),
            (1, "Vivid"),
            (2, "Neutral"),
            (3, "Portrait"),
            (4, "Landscape"),
            (5, "B&W"),
            (6, "Clear"),
            (7, "Deep"),
            (8, "Light"),
            (9, "Sunset"),
            (10, "Night View/Portrait"),
            (11, "Autumn Leaves"),
            (13, "Sepia"),
            (15, "FL"),
            (16, "VV2"),
            (17, "IN"),
            (18, "SH"),
            (255, "Off"),
        ])]),
        tag(0x0052, "Sharpness", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x005a, "DistortionCorrParamsPresent", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        tag(0x005b, "DistortionCorrection", &[PrintMap(&[(0, "None"), (1, "Applied")])]),
        tag(0x005d, "LensFormat", &[
            Condition(|cx| !cx.model().starts_with("DSC-")),
            PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")]),
        ]),
        tag(0x005e, "LensMount", &[
            DataMember("LensMount"),
            RawConv(lens_mount_raw),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x0060, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x0062, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x0064, "DistortionCorrParams", &[Condition(|cx| !cx.model().starts_with("DSC-")), Format("int16s[16]")]),
        tag(0x0342, "LensZoomPosition", &[
            Condition(|cx| {
                !re!(concat!(
                    "^(ILCA-|ILCE-(7RM2|7M3|7RM3A?|7RM4A?|7SM2|6100|6300|6400|6500|6600|7C|9|9M2)|",
                    "DSC-(HX80|HX90V|HX99|RX0|RX10M2|RX10M3|RX10M4|RX100M4|RX100M5|RX100M5A|RX100M6|",
                    "RX100M7|WX500)|ZV-)",
                )).is_match(cx.model())
            }),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.0f%%", v / 10.24)),
            PrintConvInv(lens_zoom_position_print_inv),
        ]),
        tag(0x034a, "VignettingCorrParams", &[
            Condition(|cx| re!(r"^(ILCA-(68|77M2)|ILCE-(5000|5100|6000|7|7R|7S|QX1)|Lusso)\b").is_match(cx.model())),
            Format("int16s[16]"),
        ]),
        tag(0x034e, "LensZoomPosition", &[
            Condition(|cx| {
                re!(concat!(
                    "^(DSC-(RX100M5|RX100M5A|RX100M6|RX100M7|RX10M4|HX99)|ILCE-(6100|6400|6600|7C|7M3|",
                    "7RM3A?|7RM4A?|9M2)|ZV-E10)",
                )).is_match(cx.model())
            }),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.0f%%", v / 10.24)),
            PrintConvInv(lens_zoom_position_print_inv),
        ]),
        tag(0x0350, "VignettingCorrParams", &[
            Condition(|cx| re!("^(ILCE-7M2)").is_match(cx.model())),
            Format("int16s[16]"),
        ]),
        tag(0x035a, "LensZoomPosition", &[
            Condition(|cx| {
                re!("^(ILCE-(7RM2|7SM2)|DSC-(HX80|HX90V|RX10M2|RX10M3|RX100M4|WX500))").is_match(cx.model())
            }),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%.0f%%", v / 10.24)),
            PrintConvInv(lens_zoom_position_print_inv),
        ]),
        tag(0x035c, "VignettingCorrParams", &[
            Condition(|cx| {
                re!("^(ILCA-99M2|ILCE-(6100|6400|6500|6600|7C|7M3|7RM3A?|7RM4A?|9|9M2)|ZV-E10)").is_match(cx.model())
            }),
            Format("int16s[16]"),
        ]),
        tag(0x0368, "VignettingCorrParams", &[
            Condition(|cx| re!("^(ILCE-(6300|7RM2|7SM2))").is_match(cx.model())),
            Format("int16s[16]"),
        ]),
        tag(0x037c, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!(r"^(ILCA-(68|77M2)|ILCE-(5000|5100|6000|7|7R|7S|QX1)|Lusso)\b").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x0384, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!("^(ILCE-7M2)").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x039c, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!("^(ILCE-(6300|7RM2|7SM2))").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x03b0, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!("^(ILCA-99M2|ILCE-6500)").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x03b8, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!("^(ILCE-(6100|6400|6600|7C|7M3|7RM3A?|7RM4A?|9|9M2)|ZV-E10)").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
    ],
    ..TableDef::new("Sony::Tag9405b")
};

pub static TAG9406: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0x0005, "BatteryTemperature", &[
            ValueConv(|v, _| (v - 32) / 1.8),
            ValueConvInv(|v, _| v * 1.8 + 32),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
            PrintConvInv(|v, _| re!(r"\s*C").replace(v, "")),
        ]),
        tag(0x0006, "BatteryLevelGrip1", &[
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| re!(r"\s*%").replace(v, "")),
        ]),
        tag(0x0007, "BatteryLevel", &[
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| re!(r"\s*%").replace(v, "")),
        ]),
        tag(0x0008, "BatteryLevelGrip2", &[
            Condition(|cx| !re!("^(ILCE-(7|7R)|Lusso)$").is_match(cx.model())),
            RawConv(|v, _| when(v.truthy() && v != 255, v)),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| re!(r"\s*%").replace(v, "")),
        ]),
    ],
    ..TableDef::new("Sony::Tag9406")
};

/// Tag9406b.
pub static TAG9406B: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0001), id(0x0004), id(0x0006)],
    tags: &[
        tag(0x0001, "Battery2", &[
            Hidden,
            RawConv(|v, cx| {
                cx.set("Battery2", v);
                unless(cx.option("Unknown") < 2, v)
            }),
        ]),
        tag(0x0004, "BatteryStatus1", &[
            Hidden,
            RawConv(|v, cx| {
                cx.set("BatteryStatus1", v);
                unless(cx.option("Unknown") < 2, v)
            }),
        ]),
        tag(0x0005, "BatteryLevel", &[
            Condition(|cx| cx.get("BatteryStatus1") != 5),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| re!(r"\s*%").replace(v, "")),
        ]),
        tag(0x0006, "BatteryStatus2", &[
            Condition(|cx| cx.get("Battery2") == 1),
            Hidden,
            RawConv(|v, cx| {
                cx.set("BatteryStatus2", v);
                unless(cx.option("Unknown") < 2, v)
            }),
        ]),
        tag(0x0007, "BatteryLevel2", &[
            Condition(|cx| cx.get("Battery2") == 1 && cx.get("BatteryStatus2") != 5),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| re!(r"\s*%").replace(v, "")),
        ]),
    ],
    ..TableDef::new("Sony::Tag9406b")
};

pub static TAG940A: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0x0004, "AFPointsSelected", &[
        Format("int32u"),
        PrintLookup(&Lookup {
            numbers: &[
                (0, "(none)"),
                (30721, "Center Zone"),
                (98844, "Right Zone"),
                (262143, "(all LA-EA4)"),
                (394688, "Left Zone"),
                (2147483647, "(all)"),
                (4294967295, "n/a"),
            ],
            bits: Some(&[
                (0, "Center"),
                (1, "Top"),
                (2, "Upper-right"),
                (3, "Right"),
                (4, "Lower-right"),
                (5, "Bottom"),
                (6, "Lower-left"),
                (7, "Left"),
                (8, "Upper-left"),
                (9, "Far Right"),
                (10, "Far Left"),
                (11, "Upper-middle"),
                (12, "Near Right"),
                (13, "Lower-middle"),
                (14, "Near Left"),
                (15, "Upper Far Right"),
                (16, "Lower Far Right"),
                (17, "Lower Far Left"),
                (18, "Upper Far Left"),
            ]),
            ..Lookup::EMPTY
        }),
    ])],
    ..TableDef::new("Sony::Tag940a")
};

pub static TAG940C: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0x0008)],
    tags: &[
        tag(0x0008, "LensMount2", &[
            RawConv(|v, cx| cx.keep("LensMount", v)),
            PrintMap(&[(0, "Unknown"), (1, "A-mount (1)"), (4, "E-mount"), (5, "A-mount (5)")]),
        ]),
        tag(0x0009, "LensType3", &[
            Format("int16u"),
            RawConv(|v, cx| when(cx.get("LensMount") != 0 || v > 0 && v < 32784, v)),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x000b, "CameraE-mountVersion", &[
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%x.%.2x", v >> 8, v & 0xff)),
            PrintConvInv(lens_e_mount_version_print_inv),
        ]),
        tag(0x000d, "LensE-mountVersion", &[
            Condition(|cx| cx.get("LensMount") != 0),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("%x.%.2x", v >> 8, v & 0xff)),
            PrintConvInv(lens_e_mount_version_print_inv),
        ]),
        tag(0x0014, "LensFirmwareVersion", &[
            Condition(|cx| cx.get("LensMount") != 0),
            Format("int16u"),
            PrintConv(|v, _| sprintf!("Ver.%.2x.%.3d", v >> 8, v & 0xff)),
        ]),
    ],
    ..TableDef::new("Sony::Tag940c")
};

pub static TAG940E: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    first_entry: Some(0),
    tags: &[
        tag(0x1a06, "TiffMeteringImageWidth", &[Condition(tiff_metering_image_width_condition)]),
        tag(0x1a07, "TiffMeteringImageHeight", &[Condition(tiff_metering_image_width_condition)]),
        tag(0x1a08, "TiffMeteringImage", &[
            Condition(tiff_metering_image_width_condition),
            Format("undef[2640]"),
            ValueConv(|v, cx| {
                if v.len() < 2640 {
                    return Undef;
                }
                if !cx.option("Binary").truthy() {
                    return binary("Binary data 2640 bytes");
                }
                // (there is only the brightness)
                metering_image(v, 44, [0; 3], |n| logarithmic(u16::from_le_bytes(n)))
            }),
        ]),
    ],
    ..TableDef::new("Sony::Tag940e")
};

/// Tag 0x9416 decoding.
pub static TAG9416: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_enciphered),
    write: Some(write_enciphered),
    check: Some(ExifTool::check_binary_data),
    format: "int8u",
    first_entry: Some(0),
    data_members: &[id(0x0000), id(0x0037)],
    tags: &[
        tag(0x0000, "Tag9416_0000", &[
            Hidden,
            Hook(|cx| {
                if re!("^(ILCE-(7M5|7RM6))").is_match(cx.model()) {
                    cx.var_size += 4;
                }
            }),
            RawConv(|v, cx| {
                cx.set("TagVersion", v);
                Undef
            }),
            PrintConv(|v, _| sprintf!("%3d", v)),
        ]),
        tag(0x0004, "SonyISO", &[
            Format("int16u"),
            ValueConv(|v, _| 100 * pow(2, 16 - v / 256)),
            ValueConvInv(|v, _| 256 * (16 - ln(v / 100) / LN_2)),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0006, "StopsAboveBaseISO", &[
            Format("int16u"),
            ValueConv(|v, _| 16 - v / 256),
            ValueConvInv(|v, _| (16 - v) * 256),
            PrintConv(|v, _| if v.truthy() { sprintf!("%.1f", v) } else { v.clone() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x000a, "SonyExposureTime2", &[
            Format("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(2, 16 - v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { int((16 - ln(v) / LN_2) * 256 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { convert_fraction(v) }),
        ]),
        tag(0x000c, "ExposureTime", &[
            Format("rational32u"),
            PrintConv(|v, _| if v.truthy() { print_exposure_time(v) } else { "Bulb".into() }),
            PrintConvInv(|v, _| if v.lc() == "bulb" { 0.into() } else { v.clone() }),
        ]),
        tag(0x0010, "SonyFNumber2", &[
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0012, "SonyMaxApertureValue", &[
            Format("int16u"),
            ValueConv(|v, _| pow(2, (v / 256 - 16) / 2)),
            ValueConvInv(|v, _| (ln(v) * 2 / LN_2 + 16) * 256),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x001d, "SequenceImageNumber", &[Format("int32u"), ValueConv(|v, _| v + 1), ValueConvInv(|v, _| v - 1)]),
        tag(0x002b, "ReleaseMode2", &[
            Hook(|cx| {
                if re!("^(ILCE-(7M5|7RM6))").is_match(cx.model()) {
                    cx.var_size -= 2;
                }
            }),
            PrintMap(RELEASE_MODE2),
        ]),
        tag(0x0035, "ExposureProgram", &[Priority(0), PrintMap(SONY_EXPOSURE_PROGRAM3)]),
        tag(0x0037, "CreativeStyle", &[
            Hook(|cx| {
                if re!("^(ILME-FX2|DSC-RX10M5|ILCE-(7M5|7RM6))").is_match(cx.model()) {
                    cx.var_size += 1;
                }
            }),
            PrintMap(&[
                (0, "Standard"),
                (1, "Vivid"),
                (2, "Neutral"),
                (3, "Portrait"),
                (4, "Landscape"),
                (5, "B&W"),
                (6, "Clear"),
                (7, "Deep"),
                (8, "Light"),
                (9, "Sunset"),
                (10, "Night View/Portrait"),
                (11, "Autumn Leaves"),
                (13, "Sepia"),
                (15, "FL"),
                (16, "VV2"),
                (17, "IN"),
                (18, "SH"),
                (19, "FL2"),
                (20, "FL3"),
                (255, "Off"),
            ]),
        ]),
        tag(0x0048, "LensMount", &[
            Condition(|cx| !re!("^(DSC-)").is_match(cx.model())),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount"), (3, "A-mount (3)")]),
        ]),
        tag(0x0049, "LensFormat", &[
            Condition(|cx| !re!("^(DSC-)").is_match(cx.model())),
            PrintMap(&[(0, "Unknown"), (1, "APS-C"), (2, "Full-frame")]),
        ]),
        tag(0x004a, "LensMount", &[
            DataMember("LensMount"),
            RawConv(|v, cx| {
                cx.set("LensMount", v);
                unless(re!("^(DSC-)").is_match(cx.model()), v)
            }),
            PrintMap(&[(0, "Unknown"), (1, "A-mount"), (2, "E-mount")]),
        ]),
        tag(0x004b, "LensType2", &[
            Condition(|cx| cx.get("LensMount") == 2),
            Format("int16u"),
            PrintLookup(&SONY_LENS_TYPES2),
        ]),
        tag(0x004d, "LensType", &[
            Condition(|cx| cx.get("LensMount") == 1),
            Priority(0),
            Format("int16u"),
            ValueConvInv(|v, _| if v & 0xff00 == 0x8000 { 0.into() } else { int(v) }),
            PrintLookup(&SONY_LENS_TYPES),
        ]),
        tag(0x004f, "DistortionCorrParams", &[Format("int16s[16]")]),
        tag(0x0070, "PictureProfile", &[PrintMap(PICTURE_PROFILE2010)]),
        tag(0x0071, "FocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x0073, "MinFocalLength", &[
            Format("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x0075, "MaxFocalLength", &[
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(" ?mm").replace(v, "")),
        ]),
        tag(0x0702, "VignettingCorrParams", &[
            Condition(|cx| re!(r"^(ILCE-7M5)\b").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x0708, "VignettingCorrParams", &[
            Condition(|cx| re!(r"^(ILCE-7RM6)\b").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x074a, "APS-CSizeCapture", &[
            Condition(|cx| re!("^(ILCE-7M5)").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x074f, "APS-CSizeCapture", &[
            Condition(|cx| re!("^(ILCE-7RM6)").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x083b, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!("^(ILCE-7M5)").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x0843, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!("^(ILCE-7RM6)").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x088f, "VignettingCorrParams", &[
            Condition(|cx| re!(r"^(ILCE-(1|7SM3)|ILME-FX3A?)\b").is_match(cx.model())),
            Format("int16s[16]"),
        ]),
        tag(0x0891, "VignettingCorrParams", &[
            Condition(|cx| re!("^(ILCE-7M4)").is_match(cx.model())),
            Format("int16s[16]"),
        ]),
        tag(0x089d, "VignettingCorrParams", &[
            Condition(|cx| {
                re!(r"^(ILCE-(1M2|6700|7CM2|7CR|7RM5)|ILME-(FX2|FX30)|ZV-(E1|E10M2))\b").is_match(cx.model())
            }),
            Format("int16s[32]"),
        ]),
        tag(0x08b5, "APS-CSizeCapture", &[
            Condition(|cx| re!(r"^(ILCE-(1|7SM3)|ILME-FX3A?)\b").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x08b7, "APS-CSizeCapture", &[
            Condition(|cx| re!("^(ILCE-7M4)").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x08e5, "APS-CSizeCapture", &[
            Condition(|cx| re!(r"^(ILCE-(1M2|7CM2|7CR|7RM5)|ZV-E1)\b").is_match(cx.model())),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x0914, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!(r"^(ILCE-(1|7SM3)|ILME-FX3A?)\b").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x0916, "ChromaticAberrationCorrParams", &[
            Condition(|cx| re!("^(ILCE-7M4)").is_match(cx.model())),
            Format("int16s[32]"),
        ]),
        tag(0x0945, "ChromaticAberrationCorrParams", &[
            Condition(|cx| {
                re!(r"^(ILCE-(1M2|6700|7CM2|7CR|7RM5)|ILME-(FX2|FX30)|ZV-(E1|E10M2))\b").is_match(cx.model())
            }),
            Format("int16s[32]"),
        ]),
    ],
    ..TableDef::new("Sony::Tag9416")
};

/// Tags found in 'rtmd' timed metadata in ILCE-7S/DSC-RX100M6 MP4 videos.
pub static RTMD: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_rtmd),
    tags: &[
        tag(0x060e, "Sony_rtmd_0x060e", &[Unknown, Hidden, Format("int8u")]),
        tag(0x3210, "Sony_rtmd_0x3210", &[Unknown, Hidden, Format("int8u")]),
        tag(0x3219, "Sony_rtmd_0x3219", &[Unknown, Hidden, Format("int8u")]),
        tag(0x321a, "Sony_rtmd_0x321a", &[Unknown, Hidden, Format("int8u")]),
        tag(0x8000, "FNumber", &[
            Format("int16u"),
            ValueConv(|v, _| pow(2, 8 - v / 8192)),
            PrintConv(|v, _| print_f_number(v)),
        ]),
        tag(0x8001, "Sony_rtmd_0x8001", &[Unknown, Hidden, Format("int16u")]),
        tag(0x8004, "Sony_rtmd_0x8004", &[Unknown, Hidden, Format("int16u")]),
        tag(0x8005, "Sony_rtmd_0x8005", &[Unknown, Hidden, Format("int16u")]),
        tag(0x800a, "Sony_rtmd_0x800a", &[Unknown, Hidden, Format("int16u")]),
        tag(0x800b, "Sony_rtmd_0x800b", &[Unknown, Hidden, Format("int16u")]),
        tag(0x8100, "Sony_rtmd_0x8100", &[Unknown, Hidden, Format("int8u")]),
        tag(0x8101, "Sony_rtmd_0x8101", &[Unknown, Hidden, Format("int8u")]),
        tag(0x8104, "Sony_rtmd_0x8104", &[Unknown, Hidden, Format("int16u")]),
        tag(0x8105, "Sony_rtmd_0x8105", &[Unknown, Hidden, Format("int16u")]),
        tag(0x8106, "FrameRate", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(0x8109, "ExposureTime", &[Format("rational64u"), PrintConv(|v, _| print_exposure_time(v))]),
        tag(0x810a, "MasterGainAdjustment", &[
            Format("int16u"),
            ValueConv(|v, _| v / 100),
            PrintConv(|v, _| sprintf!("%.2f dB", v)),
        ]),
        tag(0x810b, "ISO", &[Format("int16u")]),
        tag(0x810c, "ElectricalExtenderMagnification", &[Format("int16u")]),
        tag(0x810d, "Sony_rtmd_0x810d", &[Unknown, Hidden, Format("int8u")]),
        tag(0x8114, "SerialNumber", &[Format("string")]),
        tag(0x8115, "Sony_rtmd_0x8115", &[Unknown, Hidden, Format("int16u")]),
        tag(0x8500, "GPSVersionID", &[Group2("Location"), Format("int8u"), PrintConv(|v, _| v.tr(" ", ".", ""))]),
        tag(0x8501, "GPSLatitudeRef", &[
            Group2("Location"),
            Format("string"),
            PrintText(&[("N", "North"), ("S", "South")]),
        ]),
        tag(0x8502, "GPSLatitude", &[
            Group2("Location"),
            Format("rational64u"),
            ValueConv(gps_degrees),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(0x8503, "GPSLongitudeRef", &[
            Group2("Location"),
            Format("string"),
            PrintText(&[("E", "East"), ("W", "West")]),
        ]),
        tag(0x8504, "GPSLongitude", &[
            Group2("Location"),
            Format("rational64u"),
            ValueConv(gps_degrees),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(0x8507, "GPSTimeStamp", &[
            Group2("Time"),
            Format("rational64u"),
            ValueConv(gps_time),
            PrintConv(|v, _| print_time_stamp(&v.to_str()).into()),
        ]),
        tag(0x8509, "GPSStatus", &[
            Group2("Location"),
            Format("string"),
            PrintText(&[("A", "Measurement Active"), ("V", "Measurement Void")]),
        ]),
        tag(0x850a, "GPSMeasureMode", &[
            Group2("Location"),
            Format("string"),
            PrintMap(&[(2, "2-Dimensional Measurement"), (3, "3-Dimensional Measurement")]),
        ]),
        tag(0x8512, "GPSMapDatum", &[Group2("Location"), Format("string")]),
        tag(0x851d, "GPSDateStamp", &[
            Group2("Time"),
            Format("string"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
        ]),
        tag(0xe000, "Sony_rtmd_0xe000", &[Unknown, Hidden, Format("int8u")]),
        tag(0xe300, "Sony_rtmd_0xe300", &[Unknown, Hidden, Format("int8u")]),
        tag(0xe301, "Sony_rtmd_0xe301", &[Unknown, Hidden, Format("int32u")]),
        tag(0xe302, "Sony_rtmd_0xe302", &[Unknown, Hidden, Format("int8u")]),
        tag(0xe303, "WhiteBalance", &[
            Format("int8u"),
            PrintMap(&[
                (1, "Incandescent"),
                (2, "Fluorescent"),
                (4, "Daylight"),
                (5, "Cloudy"),
                (6, "Custom"),
                (255, "Preset"),
            ]),
        ]),
        tag(0xe304, "DateTime", &[
            Group2("Time"),
            Format("undef"),
            ValueConv(|v, _| {
                let a = unpack("x1H4H2H2H2H2H2", v);
                cat![a[0], ":", a[1], ":", a[2], " ", a[3], ":", a[4], ":", a[5]]
            }),
            PrintConv(print_date),
        ]),
        tag(0xe435, "Sony_rtmd_0xe435", &[Unknown, Hidden, Format("int32u")]),
        tag(0xe437, "Sony_rtmd_0xe437", &[Unknown, Hidden, Format("int32s")]),
        tag(0xe43b, "PitchRollYaw", &[Format("int16s"), RawConv(|v, _| v.substr_from(8))]),
        tag(0xe445, "Sony_rtmd_0xe445", &[Unknown, Hidden, Format("int32u")]),
        tag(0xe44b, "Accelerometer", &[Format("int16s"), RawConv(|v, _| v.substr_from(8))]),
    ],
    ..TableDef::new("Sony::rtmd")
};

fn lens_e_mount_version_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let a = v.split(".");
    hex(&a[0]) << 8 | hex(&a[1])
}

fn face1_position_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = v.words().map(|t| t * 15);
    cat![v[1], " ", v[0], " ", v[3], " ", v[2]]
}

fn face1_position_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = v.words().map(|t| int(t / 15 + 0.5));
    cat![v[1], " ", v[0], " ", v[3], " ", v[2]]
}

fn sony_date_time_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = unpack("vC*", v);
    sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", v)
}

fn sony_date_time_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = re!(r"\d+").find_all(v);
    if v.len() != 6 {
        return Undef;
    }
    pack!("vC*", v)
}

fn focal_length_condition(cx: &mut Cx<'_>) -> bool {
    re!(r"^(SLT-A58|ILCE-(3000|3500)|NEX-3N|DSC-(HX300|HX50V|WX60|WX80|WX200|WX300|TX30))\b").is_match(cx.model())
}

fn lens_mount_raw(v: &Value, cx: &mut Cx<'_>) -> Value {
    cx.set("LensMount", v);
    unless(cx.model().starts_with("DSC-"), v)
}

fn lens_zoom_position_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = re!(" ?%$").replace(v, "");
    v * 10.24
}

fn tiff_metering_image_width_condition(cx: &mut Cx<'_>) -> bool {
    re!(r"^(ILCE-(6300|6500|7M3|7RM2|7RM3A?|7SM2|9))\b").is_match(cx.model())
        && !re!("^ILCE-9 (v5.0|v6.0)").is_match(cx.get("Software"))
}

/// This data is only read if it is needed.
fn hidden_data(_: &Value, cx: &mut Cx<'_>) -> Value {
    let is_requested = cx.req_tag_lookup.contains(&b"hiddendata"[..]);
    let has_dump = cx.option("HtmlDump").truthy();
    if !is_requested && !cx.option("Validate").truthy() && !has_dump {
        return Undef;
    }
    let (start, length) = (cx.val[0].to_int(), cx.val[1].to_int());
    let mut fixed = start;
    let data = read_hidden_data(cx, &mut fixed, length);
    if has_dump && data.is_some() {
        let note = if fixed == start { "" } else { " <span class=V>(fixed)</span>" };
        cx.hdump(fixed, length, &format!("(Sony HiddenData){note}"), None, 0x08, None);
    }
    match data {
        Some(data) if is_requested => binary(data),
        _ => Undef,
    }
}

/// The header of a preview has its size.
fn preview_image_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if !v.truthy() {
        return "none".into();
    }
    let info = ExifTool::new().image_info(v.to_str().to_vec(), &["ImageWidth", "ImageHeight"]);
    let get = |name: &str| info.get(name).filter(|n| n.truthy());
    let (Some(width), Some(height)) = (get("ImageWidth"), get("ImageHeight")) else { return Undef };
    let size = cat![set32u(width), set32u(height)];
    cat![set32u(v.len() as i64), size, "\0\0\0\0\0\0\0\0", size, "\0\0\0\0", v]
}

/// "Group 07050808, Shot 1/4 (0xbe)" or "Group 07050808, Composed 4-shot (0xbe)"
fn pixel_shift(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if inverse {
        let v = re!(r"(?i)Composed (\d+)-shot").replace(v, "Shot 0/$1");
        let group = re!(r"(?i)^(?:Group)?\s*(\d+)[, ]+(?:Shot\s*)?(\d+)[/ ](\d+)\s*\(?(\w+)\)?");
        return group.changed(v, "$1 $2 $3 $4").into();
    }
    let shot = re!(r"(\d+) (\d+) (\d+) (\w+)").changed(v, "Group $1, Shot $2/$3 ($4)");
    shot.map(|shot| re!(r"(?i)Shot 0+/0*(\d+)\b").replace(shot, "Composed $1-shot")).into()
}

/// Columns of numbers. `first` is the format of the first three, and `more` is how often three others follow.
fn meter_info(v: &Value, first: &str, more: usize) -> Value {
    let format = first.to_string() + &" %3d %4d %6d".repeat(more);
    sprintf!(&format[..], v.words())
}

/// The data with the other byte order for numbers with 16 bits.
fn swap_bytes(v: &Value) -> Value {
    pack!("v*", unpack("n*", v))
}

fn gps_degrees(v: &Value, _: &mut Cx<'_>) -> Value {
    require("GPS");
    to_degrees(&v.to_str(), false, None)
}

fn gps_time(v: &Value, _: &mut Cx<'_>) -> Value {
    require("GPS");
    convert_time_stamp(v).into()
}
