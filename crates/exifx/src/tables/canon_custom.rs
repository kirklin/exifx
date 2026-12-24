// SPDX-License-Identifier: GPL-3.0-or-later
//! Read and write Canon Custom functions.

use super::Cx;
use super::def::{choice, id, info, tag, Conv, Lookup, Names, TableDef};
use super::def::Attr::*;
use crate::formats::canon::{canon_ev, canon_ev_inv};
use crate::formats::canon_custom::{
    check_canon_custom, convert_pfn, convert_pfn_inv, eval_fraction, process_canon_custom, process_canon_custom2,
    write_canon_custom, write_canon_custom2,
};
use crate::formats::exif::{convert_fraction, print_exposure_time};
use crate::value::*;
use crate::write::exif::check_exif;

/// Custom functions for unknown cameras.
pub static FUNCS_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    tags: &[],
    ..TableDef::new("CanonCustom::FuncsUnknown")
};

pub static ON_OFF: Names = &[(0, "On"), (1, "Off")];

pub static DISABLE_ENABLE: Names = &[(0, "Disable"), (1, "Enable")];

pub static ENABLE_DISABLE: Names = &[(0, "Enable"), (1, "Disable")];

/// Names of the bits of UsableShootingModes.
static SHOOTING_MODES: Names = &[
    (0, "P"),
    (1, "Tv"),
    (2, "Av"),
    (3, "M"),
    (4, "Bulb"),
    (5, "C1"),
    (6, "C2"),
    (7, "C3"),
    (8, "Fv"),
];

/// Custom functions for 10D.
pub static FUNCTIONS_10D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    write: Some(write_canon_custom),
    check: Some(check_canon_custom),
    writable: "int8u",
    tags: &[
        tag(0x0001, "SetButtonWhenShooting", &[PrintMap(&[
            (0, "Normal (disabled)"),
            (1, "Image quality"),
            (2, "Change parameters"),
            (3, "Menu display"),
            (4, "Image playback"),
        ])]),
        tag(0x0002, "ShutterReleaseNoCFCard", &[
            Description("Shutter Release W/O CF Card"),
            PrintMap(&[(0, "Yes"), (1, "No")]),
        ]),
        tag(0x0003, "FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/200 Fixed")])]),
        tag(0x0004, "Shutter-AELock", &[PrintMap(&[
            (0, "AF/AE lock"),
            (1, "AE lock/AF"),
            (2, "AF/AF lock, No AE lock"),
            (3, "AE/AF, No AE lock"),
        ])]),
        tag(0x0005, "AFAssist", &[PrintMap(&[
            (0, "Emits/Fires"),
            (1, "Does not emit/Fires"),
            (2, "Only ext. flash emits/Fires"),
            (3, "Emits/Does not fire"),
        ])]),
        tag(0x0006, "ExposureLevelIncrements", &[PrintMap(&[(0, "1/2 Stop"), (1, "1/3 Stop")])]),
        tag(0x0007, "AFPointRegistration", &[PrintMap(&[
            (0, "Center"),
            (1, "Bottom"),
            (2, "Right"),
            (3, "Extreme Right"),
            (4, "Automatic"),
            (5, "Extreme Left"),
            (6, "Left"),
            (7, "Top"),
        ])]),
        tag(0x0008, "RawAndJpgRecording", &[PrintMap(&[
            (0, "RAW+Small/Normal"),
            (1, "RAW+Small/Fine"),
            (2, "RAW+Medium/Normal"),
            (3, "RAW+Medium/Fine"),
            (4, "RAW+Large/Normal"),
            (5, "RAW+Large/Fine"),
        ])]),
        tag(0x0009, "AEBSequenceAutoCancel", &[
            Description("AEB Sequence/Auto Cancel"),
            PrintMap(&[(0, "0,-,+/Enabled"), (1, "0,-,+/Disabled"), (2, "-,0,+/Enabled"), (3, "-,0,+/Disabled")]),
        ]),
        tag(0x000a, "SuperimposedDisplay", &[PrintMap(ON_OFF)]),
        tag(0x000b, "MenuButtonDisplayPosition", &[PrintMap(&[
            (0, "Previous (top if power off)"),
            (1, "Previous"),
            (2, "Top"),
        ])]),
        tag(0x000c, "MirrorLockup", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x000d, "AssistButtonFunction", &[PrintMap(&[
            (0, "Normal"),
            (1, "Select Home Position"),
            (2, "Select HP (while pressing)"),
            (3, "Av+/- (AF point by QCD)"),
            (4, "FE lock"),
        ])]),
        tag(0x000e, "FillFlashAutoReduction", &[PrintMap(ENABLE_DISABLE)]),
        tag(0x000f, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
        tag(0x0010, "SafetyShiftInAvOrTv", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0011, "LensAFStopButton", &[PrintMap(&[
            (0, "AF stop"),
            (1, "AF start"),
            (2, "AE lock while metering"),
            (3, "AF point: M->Auto/Auto->ctr"),
            (4, "One Shot <-> AI servo"),
            (5, "IS start"),
        ])]),
    ],
    ..TableDef::new("CanonCustom::Functions10D")
};

pub static OFF_ON: Names = &[(0, "Off"), (1, "On")];

/// Custom functions for the 1D CanonCustom (keys are custom function number)
pub static FUNCTIONS_1D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    write: Some(write_canon_custom),
    check: Some(check_canon_custom),
    writable: "int8u",
    tags: &[
        tag(0x0000, "FocusingScreen", &[PrintMap(&[(0, "Ec-N, R"), (1, "Ec-A,B,C,CII,CIII,D,H,I,L")])]),
        tag(0x0001, "FinderDisplayDuringExposure", &[PrintMap(OFF_ON)]),
        tag(0x0002, "ShutterReleaseNoCFCard", &[
            Description("Shutter Release W/O CF Card"),
            PrintMap(&[(0, "Yes"), (1, "No")]),
        ]),
        tag(0x0003, "ISOSpeedExpansion", &[Description("ISO Speed Expansion"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0004, "ShutterAELButton", &[
            Description("Shutter Button/AEL Button"),
            PrintMap(&[
                (0, "AF/AE lock stop"),
                (1, "AE lock/AF"),
                (2, "AF/AF lock, No AE lock"),
                (3, "AE/AF, No AE lock"),
            ]),
        ]),
        tag(0x0005, "ManualTv", &[
            Description("Manual Tv/Av For M"),
            PrintMap(&[
                (0, "Tv=Main/Av=Control"),
                (1, "Tv=Control/Av=Main"),
                (2, "Tv=Main/Av=Main w/o lens"),
                (3, "Tv=Control/Av=Main w/o lens"),
            ]),
        ]),
        tag(0x0006, "ExposureLevelIncrements", &[PrintMap(&[
            (0, "1/3-stop set, 1/3-stop comp."),
            (1, "1-stop set, 1/3-stop comp."),
            (2, "1/2-stop set, 1/2-stop comp."),
        ])]),
        tag(0x0007, "USMLensElectronicMF", &[PrintMap(&[
            (0, "Turns on after one-shot AF"),
            (1, "Turns off after one-shot AF"),
            (2, "Always turned off"),
        ])]),
        tag(0x0008, "LCDPanels", &[
            Description("Top/Back LCD Panels"),
            PrintMap(&[
                (0, "Remain. shots/File no."),
                (1, "ISO/Remain. shots"),
                (2, "ISO/File no."),
                (3, "Shots in folder/Remain. shots"),
            ]),
        ]),
        tag(0x0009, "AEBSequenceAutoCancel", &[
            Description("AEB Sequence/Auto Cancel"),
            PrintMap(&[(0, "0,-,+/Enabled"), (1, "0,-,+/Disabled"), (2, "-,0,+/Enabled"), (3, "-,0,+/Disabled")]),
        ]),
        tag(0x000a, "AFPointIllumination", &[PrintMap(&[
            (0, "On"),
            (1, "Off"),
            (2, "On without dimming"),
            (3, "Brighter"),
        ])]),
        tag(0x000b, "AFPointSelection", &[PrintMap(&[
            (0, "H=AF+Main/V=AF+Command"),
            (1, "H=Comp+Main/V=Comp+Command"),
            (2, "H=Command only/V=Assist+Main"),
            (3, "H=FEL+Main/V=FEL+Command"),
        ])]),
        tag(0x000c, "MirrorLockup", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x000d, "AFPointSpotMetering", &[
            Description("No. AF Points/Spot Metering"),
            PrintMap(&[
                (0, "45/Center AF point"),
                (1, "11/Active AF point"),
                (2, "11/Center AF point"),
                (3, "9/Active AF point"),
            ]),
        ]),
        tag(0x000e, "FillFlashAutoReduction", &[PrintMap(ENABLE_DISABLE)]),
        tag(0x000f, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
        tag(0x0010, "SafetyShiftInAvOrTv", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0011, "AFPointActivationArea", &[PrintMap(&[
            (0, "Single AF point"),
            (1, "Expanded (TTL. of 7 AF points)"),
            (2, "Automatic expanded (max. 13)"),
        ])]),
        tag(0x0012, "SwitchToRegisteredAFPoint", &[PrintMap(&[
            (0, "Assist + AF"),
            (1, "Assist"),
            (2, "Only while pressing assist"),
        ])]),
        tag(0x0013, "LensAFStopButton", &[PrintMap(&[
            (0, "AF stop"),
            (1, "AF start"),
            (2, "AE lock while metering"),
            (3, "AF point: M -> Auto / Auto -> Ctr."),
            (4, "AF mode: ONE SHOT <-> AI SERVO"),
            (5, "IS start"),
        ])]),
        tag(0x0014, "AIServoTrackingSensitivity", &[PrintMap(&[
            (0, "Standard"),
            (1, "Slow"),
            (2, "Moderately slow"),
            (3, "Moderately fast"),
            (4, "Fast"),
        ])]),
        tag(0x0015, "AIServoContinuousShooting", &[PrintMap(&[
            (0, "Shooting not possible without focus"),
            (1, "Shooting possible without focus"),
        ])]),
    ],
    ..TableDef::new("CanonCustom::Functions1D")
};

/// Custom functions used by the 1D Mark III and later models.
pub static FUNCTIONS2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom2),
    write: Some(write_canon_custom2),
    check: Some(check_exif),
    writable: "int32s",
    tags: &[
        choice(id(0x0101), &[
            info("ExposureLevelIncrements", &[
                Condition(|cx| re!(r"\b1Ds?\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "1/3-stop set, 1/3-stop comp."),
                    (1, "1-stop set, 1/3-stop comp."),
                    (2, "1/2-stop set, 1/2-stop comp."),
                ]),
            ]),
            info("ExposureLevelIncrements", &[PrintMap(&[(0, "1/3 Stop"), (1, "1/2 Stop")])]),
        ]),
        tag(0x0102, "ISOSpeedIncrements", &[PrintMap(&[(0, "1/3 Stop"), (1, "1 Stop")])]),
        choice(id(0x0103), &[
            info("ISOSpeedRange", &[
                Condition(|cx| re!(r"\b1D").is_match(cx.model())),
                Count(3),
                ValueConvs(&[
                    Conv::None,
                    Conv::Func(|v, _| {
                        if v < 2 { v.clone() } else if v < 1000 { exp((v / 8 - 9) * LN_2) * 100 } else { 0.into() }
                    }),
                    Conv::Func(|v, _| {
                        if v < 2 { v.clone() } else if v < 1000 { exp((v / 8 - 9) * LN_2) * 100 } else { 0.into() }
                    }),
                ]),
                ValueConvInvs(&[
                    Conv::None,
                    Conv::Func(|v, _| if v < 2 { v.clone() } else { int(8 * (ln(v / 100) / LN_2 + 9) + 0.5) }),
                    Conv::Func(|v, _| if v < 2 { v.clone() } else { int(8 * (ln(v / 100) / LN_2 + 9) + 0.5) }),
                ]),
                PrintConvs(&[
                    Conv::Map(DISABLE_ENABLE),
                    Conv::Func(|v, _| sprintf!("Max %.0f", v)),
                    Conv::Func(|v, _| sprintf!("Min %.0f", v)),
                ]),
                PrintConvInvs(&[
                    Conv::None,
                    Conv::Func(|v, _| {
                        if let Some(c) = re!(r"(-?[\d.]+)").captures(v) { c[1].clone() } else { 0.into() }
                    }),
                    Conv::Func(|v, _| {
                        if let Some(c) = re!(r"(-?[\d.]+)").captures(v) { c[1].clone() } else { 0.into() }
                    }),
                ]),
            ]),
            info("ISOExpansion", &[PrintMap(OFF_ON)]),
        ]),
        tag(0x0104, "AEBAutoCancel", &[PrintMap(ON_OFF)]),
        tag(0x0105, "AEBSequence", &[PrintMap(&[(0, "0,-,+"), (1, "-,0,+"), (2, "+,0,-")])]),
        choice(id(0x0106), &[
            info("AEBShotCount", &[
                Condition(|cx| re!(r"\b90D\b").is_match(cx.model())),
                PrintMap(&[(2, "2 shots"), (3, "3 shots"), (5, "5 shots"), (7, "7 shots")]),
            ]),
            info("AEBShotCount", &[
                DataCondition(|cx| cx.count == 1),
                PrintMap(&[(0, "3 shots"), (1, "2 shots"), (2, "5 shots"), (3, "7 shots")]),
            ]),
            info("AEBShotCount", &[
                Count(2),
                PrintLookup(&Lookup {
                    texts: &[
                        ("2 0", "2 shots (2 0)"),
                        ("2 1", "2 shots (2 1)"),
                        ("3 0", "3 shots (3 0)"),
                        ("5 0", "5 shots (5 0)"),
                        ("5 2", "5 shots (5 2)"),
                        ("7 0", "7 shots (7 0)"),
                        ("7 3", "7 shots (7 3)"),
                    ],
                    other: Some(aeb_shot_count),
                    ..Lookup::EMPTY
                }),
            ]),
        ]),
        tag(0x0107, "SpotMeterLinkToAFPoint", &[PrintMap(&[
            (0, "Disable (use center AF point)"),
            (1, "Enable (use active AF point)"),
        ])]),
        tag(0x0108, "SafetyShift", &[PrintMap(&[(0, "Disable"), (1, "Enable (Tv/Av)"), (2, "Enable (ISO speed)")])]),
        choice(id(0x0109), &[
            info("UsableShootingModes", &[
                DataCondition(|cx| cx.count == 1),
                Count(1),
                PrintBits(SHOOTING_MODES),
                PrintConvInv(usable_shooting_modes_print_inv),
            ]),
            info("UsableShootingModes", &[
                Count(2),
                PrintConvs(&[Conv::Map(DISABLE_ENABLE), Conv::Bits(SHOOTING_MODES)]),
                PrintConvInvs(&[Conv::None, Conv::Func(usable_shooting_modes_print_inv)]),
            ]),
        ]),
        choice(id(0x010a), &[
            info("UsableMeteringModes", &[
                DataCondition(|cx| cx.count == 1),
                Count(1),
                PrintConv(|v, _| sprintf!("Flags 0x%x", v)),
                PrintConvInv(usable_shooting_modes_print_inv),
            ]),
            info("UsableMeteringModes", &[
                Count(2),
                PrintConvs(&[Conv::Map(DISABLE_ENABLE), Conv::Func(|v, _| sprintf!("Flags 0x%x", v))]),
                PrintConvInvs(&[Conv::None, Conv::Func(usable_shooting_modes_print_inv)]),
            ]),
        ]),
        tag(0x010b, "ExposureModeInManual", &[PrintMap(&[
            (0, "Specified metering mode"),
            (1, "Evaluative metering"),
            (2, "Partial metering"),
            (3, "Spot metering"),
            (4, "Center-weighted average"),
        ])]),
        choice(id(0x010c), &[
            info("ShutterSpeedRange", &[
                DataCondition(|cx| cx.count == 3),
                Count(3),
                ValueConvs(&[
                    Conv::None,
                    Conv::Func(|v, _| exp(-(v / 8 - 7) * LN_2)),
                    Conv::Func(|v, _| exp(-(v / 8 - 7) * LN_2)),
                ]),
                ValueConvInvs(&[
                    Conv::None,
                    Conv::Func(|v, _| int(-8 * (ln(v) / LN_2 - 7) + 0.5)),
                    Conv::Func(|v, _| int(-8 * (ln(v) / LN_2 - 7) + 0.5)),
                ]),
                PrintConvs(&[
                    Conv::Map(DISABLE_ENABLE),
                    Conv::Func(|v, _| cat!["Hi ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Lo ", print_exposure_time(v)]),
                ]),
                PrintConvInvs(&[
                    Conv::None,
                    Conv::Func(|v, _| re!(r"([\d./]+)").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                ]),
            ]),
            info("ShutterSpeedRange", &[
                DataCondition(|cx| cx.count == 4),
                Count(4),
                ValueConvs(&[
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                ]),
                ValueConvInvs(&[
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                ]),
                PrintConvs(&[
                    Conv::Func(|v, _| cat!["Manual: Hi ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Lo ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Auto: Hi ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Lo ", print_exposure_time(v)]),
                ]),
                PrintConvInvs(&[
                    Conv::Func(|v, _| re!(r"([\d./]+)").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                ]),
            ]),
            info("ShutterSpeedRange", &[
                DataCondition(|cx| cx.count == 6),
                Count(6),
                ValueConvs(&[
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                    Conv::Func(|v, _| exp(-v / (1600.0 * LN_2))),
                ]),
                ValueConvInvs(&[
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                    Conv::Func(|v, _| int(-ln(v) * 1600 * LN_2 + 0.5)),
                ]),
                PrintConvs(&[
                    Conv::Func(|v, _| cat!["Mech Shutter: Hi ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Lo ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Elec 1st Curtain: Hi ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Lo ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Elec Shutter: Hi ", print_exposure_time(v)]),
                    Conv::Func(|v, _| cat!["Lo ", print_exposure_time(v)]),
                ]),
                PrintConvInvs(&[
                    Conv::Func(|v, _| re!(r"([\d./]+)$").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)$").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)$").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)$").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)$").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                    Conv::Func(|v, _| re!(r"([\d./]+)$").captures(v).map_or(0.into(), |c| eval_fraction(&c[1]))),
                ]),
            ]),
        ]),
        choice(id(0x010d), &[
            info("ApertureRange", &[
                DataCondition(|cx| cx.count == 3),
                Count(3),
                ValueConvs(&[
                    Conv::None,
                    Conv::Func(|v, _| exp((v / 8 - 1) * LN_2 / 2)),
                    Conv::Func(|v, _| exp((v / 8 - 1) * LN_2 / 2)),
                ]),
                ValueConvInvs(&[
                    Conv::None,
                    Conv::Func(|v, _| int(8 * (ln(v) * 2 / LN_2 + 1) + 0.5)),
                    Conv::Func(|v, _| int(8 * (ln(v) * 2 / LN_2 + 1) + 0.5)),
                ]),
                PrintConvs(&[
                    Conv::Map(DISABLE_ENABLE),
                    Conv::Func(|v, _| sprintf!("Closed %.2g", v)),
                    Conv::Func(|v, _| sprintf!("Open %.2g", v)),
                ]),
                PrintConvInvs(&[
                    Conv::None,
                    Conv::Func(aperture_range_print_inv),
                    Conv::Func(aperture_range_print_inv),
                ]),
            ]),
            info("ApertureRange", &[
                DataCondition(|cx| cx.count == 4),
                Count(4),
                ValueConvs(&[
                    Conv::Func(|v, _| exp(v / 2400)),
                    Conv::Func(|v, _| exp(v / 2400)),
                    Conv::Func(|v, _| exp(v / 2400)),
                    Conv::Func(|v, _| exp(v / 2400)),
                ]),
                ValueConvInvs(&[
                    Conv::Func(|_, _| {
                        // (this has a mistake in ExifTool, so these tags can't be written)
                        fail("syntax error")
                    }),
                    Conv::Func(|_, _| {
                        // (this has a mistake in ExifTool, so these tags can't be written)
                        fail("syntax error")
                    }),
                    Conv::Func(|_, _| {
                        // (this has a mistake in ExifTool, so these tags can't be written)
                        fail("syntax error")
                    }),
                    Conv::Func(|_, _| {
                        // (this has a mistake in ExifTool, so these tags can't be written)
                        fail("syntax error")
                    }),
                ]),
                PrintConvs(&[
                    Conv::Func(|v, _| sprintf!("Manual: Closed %.2g", v)),
                    Conv::Func(|v, _| sprintf!("Open %.2g", v)),
                    Conv::Func(|v, _| sprintf!("Auto: Closed %.2g", v)),
                    Conv::Func(|v, _| sprintf!("Open %.2g", v)),
                ]),
                PrintConvInvs(&[
                    Conv::Func(aperture_range_print_inv),
                    Conv::Func(aperture_range_print_inv),
                    Conv::Func(aperture_range_print_inv),
                    Conv::Func(aperture_range_print_inv),
                ]),
            ]),
        ]),
        tag(0x010e, "ApplyShootingMeteringMode", &[Count(8), PrintConvs(&[Conv::Map(DISABLE_ENABLE)])]),
        choice(id(0x010f), &[
            info("FlashSyncSpeedAv", &[
                Condition(|cx| re!(r"\b(40D|1Ds Mark III)\b").is_match(cx.model())),
                PrintMap(&[(0, "Auto"), (1, "1/250 Fixed")]),
            ]),
            info("FlashSyncSpeedAv", &[
                Condition(|cx| re!(r"\b(50D|60D|7D)\b").is_match(cx.model())),
                PrintMap(&[(0, "Auto"), (1, "1/250-1/60 Auto"), (2, "1/250 Fixed")]),
            ]),
            info("FlashSyncSpeedAv", &[
                Condition(|cx| re!(r"\b(450D|XSi|Kiss X2|1000D|XS|Kiss F)\b").is_match(cx.model())),
                PrintMap(&[(0, "Auto"), (1, "1/200 Fixed")]),
            ]),
            info("FlashSyncSpeedAv", &[
                Condition(|cx| re!(r"\bEOS-1Ds? Mark III\b").is_match(cx.model())),
                PrintMap(&[(0, "Auto"), (1, "1/300 Fixed")]),
            ]),
            info("FlashSyncSpeedAv", &[
                Condition(|cx| re!(r"\bEOS-1D Mark IV\b").is_match(cx.model())),
                PrintMap(&[(0, "Auto"), (1, "1/300-1/60 Auto"), (2, "1/300 Fixed")]),
            ]),
            info("FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/200-1/60 Auto"), (2, "1/200 Fixed")])]),
        ]),
        tag(0x0110, "AEMicroadjustment", &[Count(3), PrintConvs(&[Conv::Map(DISABLE_ENABLE)])]),
        tag(0x0111, "FEMicroadjustment", &[Count(3), PrintConvs(&[Conv::Map(DISABLE_ENABLE)])]),
        choice(id(0x0112), &[
            info("SameExposureForNewAperture", &[
                Condition(|cx| !cx.model().contains("EOS R")),
                PrintMap(&[(0, "Disable"), (1, "ISO Speed"), (2, "Shutter Speed")]),
            ]),
            info("SameExposureForNewAperture", &[PrintMap(&[
                (0, "Disable"),
                (1, "ISO Speed"),
                (2, "ISO Speed/Shutter Speed"),
                (3, "Shutter Speed"),
            ])]),
        ]),
        tag(0x0113, "ExposureCompAutoCancel", &[PrintMap(ENABLE_DISABLE)]),
        tag(0x0114, "AELockMeterModeAfterFocus", &[PrintBits(&[
            (0, "Evaluative"),
            (1, "Partial"),
            (2, "Spot"),
            (3, "Center-weighted"),
        ])]),
        tag(0x0115, "SpeedFromMeteringAutoISO", &[PrintMap(&[
            (0, "Restore Auto after metering"),
            (1, "Retain speed after metering"),
        ])]),
        tag(0x0201, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "On")])]),
        choice(id(0x0202), &[
            info("HighISONoiseReduction", &[
                Condition(|cx| {
                    re!(r"\b(50D|60D|5D Mark II|7D|500D|T1i|Kiss X3|550D|T2i|Kiss X4)\b").is_match(cx.model())
                        || re!(r"\b(600D|T3i|Kiss X5|1100D|T3|Kiss X50)\b").is_match(cx.model())
                }),
                PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Off")]),
            ]),
            info("HighISONoiseReduction", &[PrintMap(OFF_ON)]),
        ]),
        tag(0x0203, "HighlightTonePriority", &[PrintMap(DISABLE_ENABLE)]),
        choice(id(0x0204), &[
            info("AutoLightingOptimizer", &[
                Condition(|cx| re!(r"\b(50D|5D Mark II|500D|T1i|Kiss X3|1D Mark IV)\b").is_match(cx.model())),
                PrintMap(&[(0, "Standard"), (1, "Low"), (2, "Strong"), (3, "Disable")]),
            ]),
            info("AutoLightingOptimizer", &[PrintMap(ENABLE_DISABLE)]),
        ]),
        tag(0x0304, "ETTLII", &[Description("E-TTL II"), PrintMap(&[(0, "Evaluative"), (1, "Average")])]),
        tag(0x0305, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
        tag(0x0306, "FlashFiring", &[PrintMap(&[(0, "Fires"), (1, "Does not fire")])]),
        tag(0x0407, "ViewInfoDuringExposure", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0408, "LCDIlluminationDuringBulb", &[PrintMap(OFF_ON)]),
        choice(id(0x0409), &[
            info("InfoButtonWhenShooting", &[
                Condition(|cx| re!(r"\b1Ds? Mark III\b").is_match(cx.model())),
                PrintMap(&[(0, "Displays camera settings"), (1, "Displays shooting functions")]),
            ]),
            info("InfoButtonWhenShooting", &[PrintMap(&[
                (0, "Displays shooting functions"),
                (1, "Displays camera settings"),
            ])]),
        ]),
        tag(0x040a, "ViewfinderWarnings", &[PrintBits(&[
            (0, "Monochrome"),
            (1, "WB corrected"),
            (2, "One-touch image quality"),
            (3, "ISO expansion"),
            (4, "Spot metering"),
            (6, "Noise reduction"),
            (7, "HDR"),
        ])]),
        tag(0x040b, "LVShootingAreaDisplay", &[PrintMap(&[(0, "Masked"), (1, "Outlined")])]),
        tag(0x040c, "LVShootingAreaDisplay", &[PrintMap(&[(0, "Masked"), (1, "Outlined")])]),
        tag(0x0501, "USMLensElectronicMF", &[PrintMap(&[
            (0, "Enable after one-shot AF"),
            (1, "Disable after one-shot AF"),
            (2, "Disable in AF mode"),
        ])]),
        tag(0x0502, "AIServoTrackingSensitivity", &[PrintMap(&[
            (-2, "Slow"),
            (-1, "Medium Slow"),
            (0, "Standard"),
            (1, "Medium Fast"),
            (2, "Fast"),
        ])]),
        tag(0x0503, "AIServoImagePriority", &[PrintMap(&[
            (0, "1: AF, 2: Tracking"),
            (1, "1: AF, 2: Drive speed"),
            (2, "1: Release, 2: Drive speed"),
            (3, "1: Release, 2: Tracking"),
        ])]),
        tag(0x0504, "AIServoTrackingMethod", &[PrintMap(&[
            (0, "Main focus point priority"),
            (1, "Continuous AF track priority"),
        ])]),
        tag(0x0505, "LensDriveNoAF", &[PrintMap(&[(0, "Focus search on"), (1, "Focus search off")])]),
        tag(0x0506, "LensAFStopButton", &[PrintMap(&[
            (0, "AF stop"),
            (1, "AF start"),
            (2, "AE lock"),
            (3, "AF point: M->Auto/Auto->ctr"),
            (4, "One Shot <-> AI servo"),
            (5, "IS start"),
            (6, "Switch to registered AF point"),
            (7, "Spot AF"),
        ])]),
        tag(0x0507, "AFMicroadjustment", &[
            Count(5),
            PrintConvs(&[Conv::Map(&[(0, "Disable"), (1, "Adjust all by same amount"), (2, "Adjust by lens")])]),
        ]),
        choice(id(0x0508), &[
            info("AFPointAreaExpansion", &[
                Condition(|cx| re!(r"\b5D Mark II\b").is_match(cx.model())),
                PrintMap(&[(0, "Disable"), (1, "Enable")]),
            ]),
            info("AFPointAreaExpansion", &[
                Condition(|cx| re!(r"\b1Ds Mark III\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "Disable"),
                    (1, "Enable (left/right Assist AF points)"),
                    (2, "Enable (surrounding Assist AF points)"),
                ]),
            ]),
            info("AFPointAreaExpansion", &[PrintMap(&[
                (0, "Disable"),
                (1, "Left/right AF points"),
                (2, "Surrounding AF points"),
                (3, "All 45 points area"),
            ])]),
        ]),
        choice(id(0x0509), &[
            info("SelectableAFPoint", &[
                Condition(|cx| re!(r"\b1D Mark IV\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "45 points"),
                    (1, "19 points"),
                    (2, "11 points"),
                    (3, "Inner 9 points"),
                    (4, "Outer 9 points"),
                ]),
            ]),
            info("SelectableAFPoint", &[PrintMap(&[
                (0, "19 points"),
                (1, "Inner 9 points"),
                (2, "Outer 9 points"),
                (3, "19 Points, Multi-controller selectable"),
                (4, "Inner 9 Points, Multi-controller selectable"),
                (5, "Outer 9 Points, Multi-controller selectable"),
            ])]),
        ]),
        choice(id(0x050a), &[
            info("SwitchToRegisteredAFPoint", &[
                Condition(|cx| re!(r"\b1D Mark IV\b").is_match(cx.model())),
                PrintMap(&[(0, "Disable"), (1, "Switch with multi-controller"), (2, "Only while AEL is pressed")]),
            ]),
            info("SwitchToRegisteredAFPoint", &[PrintMap(DISABLE_ENABLE)]),
        ]),
        tag(0x050b, "AFPointAutoSelection", &[PrintMap(&[
            (0, "Control-direct:disable/Main:enable"),
            (1, "Control-direct:disable/Main:disable"),
            (2, "Control-direct:enable/Main:enable"),
        ])]),
        choice(id(0x050c), &[
            info("AFPointDisplayDuringFocus", &[
                Condition(|cx| re!(r"\b1D\b").is_match(cx.model())),
                PrintMap(&[(0, "On"), (1, "Off"), (2, "On (when focus achieved)")]),
            ]),
            info("AFPointDisplayDuringFocus", &[PrintMap(&[
                (0, "Selected (constant)"),
                (1, "All (constant)"),
                (2, "Selected (pre-AF, focused)"),
                (3, "Selected (focused)"),
                (4, "Disable display"),
            ])]),
        ]),
        tag(0x050d, "AFPointBrightness", &[PrintMap(&[(0, "Normal"), (1, "Brighter")])]),
        choice(id(0x050e), &[
            info("AFAssistBeam", &[
                Condition(|cx| re!(r"\b(1D Mark IV|6D)\b").is_match(cx.model())),
                PrintMap(&[(0, "Emits"), (1, "Does not emit"), (2, "IR AF assist beam only")]),
            ]),
            info("AFAssistBeam", &[PrintMap(&[
                (0, "Emits"),
                (1, "Does not emit"),
                (2, "Only ext. flash emits"),
                (3, "IR AF assist beam only"),
            ])]),
        ]),
        choice(id(0x050f), &[
            info("AFPointSelectionMethod", &[
                Condition(|cx| !re!(r"\b60D\b").is_match(cx.model())),
                PrintMap(&[(0, "Normal"), (1, "Multi-controller direct"), (2, "Quick Control Dial direct")]),
            ]),
            info("AFPointSelectionMethod", &[PrintMap(&[
                (0, "AF point button: Activate AF Sel; Rear dial: Select AF points"),
                (1, "AF point button: Auto selection; Rear dial: Manual selection"),
            ])]),
        ]),
        choice(id(0x0510), &[
            info("VFDisplayIllumination", &[
                Condition(|cx| re!(r"\b7D\b").is_match(cx.model())),
                PrintMap(&[(0, "Auto"), (1, "Enable"), (2, "Disable")]),
            ]),
            info("SuperimposedDisplay", &[PrintMap(ON_OFF)]),
        ]),
        choice(id(0x0511), &[
            info("AFDuringLiveView", &[
                Condition(|cx| re!(r"\b40D\b").is_match(cx.model())),
                PrintMap(DISABLE_ENABLE),
            ]),
            info("AFDuringLiveView", &[PrintMap(&[(0, "Disable"), (1, "Quick mode"), (2, "Live mode")])]),
        ]),
        tag(0x0512, "SelectAFAreaSelectMode", &[
            PrintConvs(&[
                Conv::Map(&[(0, "Disable"), (1, "Enable"), (2, "Register"), (3, "Select AF-modes")]),
                Conv::Func(|v, _| sprintf!("Flags 0x%x", v)),
            ]),
            PrintConvInvs(&[Conv::None, Conv::Func(usable_shooting_modes_print_inv)]),
        ]),
        tag(0x0513, "ManualAFPointSelectPattern", &[PrintMap(&[(0, "Stops at AF area edges"), (1, "Continuous")])]),
        tag(0x0514, "DisplayAllAFPoints", &[PrintMap(ENABLE_DISABLE)]),
        tag(0x0515, "FocusDisplayAIServoAndMF", &[PrintMap(ENABLE_DISABLE)]),
        tag(0x0516, "OrientationLinkedAFPoint", &[PrintMap(&[
            (0, "Same for vertical and horizontal"),
            (1, "Select different AF points"),
        ])]),
        tag(0x0517, "MultiControllerWhileMetering", &[PrintMap(&[(0, "Off"), (1, "AF point selection")])]),
        tag(0x0518, "AccelerationTracking", &[]),
        tag(0x0519, "AIServoFirstImagePriority", &[PrintMap(&[
            (-1, "Release priority"),
            (0, "Equal priority"),
            (1, "Focus priority"),
        ])]),
        tag(0x051a, "AIServoSecondImagePriority", &[PrintMap(&[
            (-1, "Shooting speed priority"),
            (0, "Equal priority"),
            (1, "Focus priority"),
        ])]),
        tag(0x051b, "AFAreaSelectMethod", &[PrintMap(&[(0, "AF area selection button"), (1, "Main dial")])]),
        tag(0x051c, "AutoAFPointColorTracking", &[PrintMap(&[(0, "On-Shot AF only"), (1, "Disable")])]),
        tag(0x051d, "VFDisplayIllumination", &[PrintConvs(&[
            Conv::Map(&[(0, "Auto"), (1, "Enable"), (2, "Disable")]),
            Conv::Map(&[(0, "Non-illuminated"), (1, "Illuminated")]),
        ])]),
        tag(0x051e, "InitialAFPointAIServoAF", &[PrintMap(&[
            (0, "Auto"),
            (1, "Initial AF point selected"),
            (2, "Manual AF point"),
        ])]),
        tag(0x060f, "MirrorLockup", &[PrintMap(&[(0, "Disable"), (1, "Enable"), (2, "Enable: Down with Set")])]),
        choice(id(0x0610), &[
            info("ContinuousShootingSpeed", &[
                DataCondition(|cx| cx.count == 6),
                Count(6),
                PrintConvs(&[
                    Conv::Map(DISABLE_ENABLE),
                    Conv::Func(|v, _| cat!["Hi ", v]),
                    Conv::Func(|v, _| cat!["Cont ", v]),
                    Conv::Func(|v, _| cat!["Lo ", v]),
                    Conv::Func(|v, _| cat!["Soft ", v]),
                    Conv::Func(|v, _| cat!["Soft LS ", v]),
                ]),
                PrintConvInvs(&[
                    Conv::None,
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                ]),
            ]),
            info("ContinuousShootingSpeed", &[
                DataCondition(|cx| cx.count == 5),
                Count(5),
                PrintConvs(&[
                    Conv::Func(|v, _| cat!["Hi ", v]),
                    Conv::Func(|v, _| cat!["Cont ", v]),
                    Conv::Func(|v, _| cat!["Lo ", v]),
                    Conv::Func(|v, _| cat!["Soft ", v]),
                    Conv::Func(|v, _| cat!["Soft LS ", v]),
                ]),
                PrintConvInvs(&[
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                ]),
            ]),
            info("ContinuousShootingSpeed", &[
                Count(3),
                PrintConvs(&[
                    Conv::Map(DISABLE_ENABLE),
                    Conv::Func(|v, _| cat!["Hi ", v]),
                    Conv::Func(|v, _| cat!["Lo ", v]),
                ]),
                PrintConvInvs(&[
                    Conv::None,
                    Conv::Func(continuous_shooting_speed_print_inv),
                    Conv::Func(continuous_shooting_speed_print_inv),
                ]),
            ]),
        ]),
        tag(0x0611, "ContinuousShotLimit", &[
            Count(2),
            PrintConvs(&[Conv::Map(DISABLE_ENABLE), Conv::Func(|v, _| cat![v, " shots"])]),
            PrintConvInvs(&[Conv::None, Conv::Func(continuous_shooting_speed_print_inv)]),
        ]),
        choice(id(0x0612), &[
            info("RestrictDriveModes", &[
                DataCondition(|cx| cx.count == 1),
                Count(1),
                PrintConv(|v, _| sprintf!("Flags 0x%x", v)),
                PrintConvInv(usable_shooting_modes_print_inv),
            ]),
            info("RestrictDriveModes", &[
                Count(2),
                PrintConvs(&[Conv::Map(DISABLE_ENABLE), Conv::Func(|v, _| sprintf!("Flags 0x%x", v))]),
                PrintConvInvs(&[Conv::None, Conv::Func(usable_shooting_modes_print_inv)]),
            ]),
        ]),
        choice(id(0x0701), &[
            info("Shutter-AELock", &[
                Condition(|cx| {
                    re!(r"\b(1000D|XS|Kiss F|500D|T1i|Kiss X3|550D|T2i|Kiss X4)\b").is_match(cx.model())
                        || re!(r"\b(600D|T3i|Kiss X5|1100D|T3|Kiss X50)\b").is_match(cx.model())
                }),
                PrintMap(&[
                    (0, "AF/AE lock"),
                    (1, "AE lock/AF"),
                    (2, "AF/AF lock, No AE lock"),
                    (3, "AE/AF, No AE lock"),
                ]),
            ]),
            info("Shutter-AELock", &[
                DataCondition(|cx| cx.count == 2),
                PrintText(&[
                    ("0 0", "AF/AE lock"),
                    ("1 0", "AE lock/AF"),
                    ("2 0", "AF/AF lock, No AE lock"),
                    ("3 0", "AE/AF, No AE lock"),
                ]),
            ]),
            info("AFAndMeteringButtons", &[
                Condition(|cx| re!(r"\b60D\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "Metering start"),
                    (1, "Metering + AF start"),
                    (2, "AE lock"),
                    (3, "AF stop"),
                    (4, "No function"),
                ]),
            ]),
            info("ShutterButtonAFOnButton", &[PrintMap(&[
                (0, "Metering + AF start"),
                (1, "Metering + AF start/AF stop"),
                (2, "Metering start/Meter + AF start"),
                (3, "AE lock/Metering + AF start"),
                (4, "Metering + AF start/disable"),
            ])]),
        ]),
        tag(0x0702, "AFOnAELockButtonSwitch", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0703, "QuickControlDialInMeter", &[PrintMap(&[
            (0, "Exposure comp/Aperture"),
            (1, "AF point selection"),
            (2, "ISO speed"),
            (3, "AF point selection swapped with Exposure comp"),
            (4, "ISO speed swapped with Exposure comp"),
        ])]),
        choice(id(0x0704), &[
            info("SetButtonWhenShooting", &[
                Condition(|cx| re!(r"\b(40D|50D|5D Mark II)\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "Normal (disabled)"),
                    (1, "Image quality"),
                    (2, "Picture style"),
                    (3, "Menu display"),
                    (4, "Image playback"),
                    (5, "Quick control screen"),
                    (6, "Record movie (Live View)"),
                ]),
            ]),
            info("SetButtonWhenShooting", &[
                Condition(|cx| re!(r"\b60D\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "Normal (disabled)"),
                    (1, "Image quality"),
                    (2, "Picture style"),
                    (3, "White balance"),
                    (4, "Flash exposure compensation"),
                    (5, "Viewfinder leveling gauge"),
                ]),
            ]),
            info("SetButtonWhenShooting", &[
                Condition(|cx| re!(r"\b(450D|XSi|Kiss X2|550D|T2i|Kiss X4|600D|T3i|Kiss X5)\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "Normal (disabled)"),
                    (1, "Image quality"),
                    (2, "Flash exposure compensation"),
                    (3, "LCD monitor On/Off"),
                    (4, "Menu display"),
                    (5, "ISO speed"),
                ]),
            ]),
            info("SetButtonWhenShooting", &[
                Condition(|cx| re!(r"\b(1100D|T3|Kiss X50)\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "Normal (disabled)"),
                    (1, "Image quality"),
                    (2, "Flash exposure compensation"),
                    (3, "LCD monitor On/Off"),
                    (4, "Menu display"),
                    (5, "Depth-of-field preview"),
                ]),
            ]),
            info("SetButtonWhenShooting", &[
                Condition(|cx| re!(r"\b(1000D|XS|Kiss F)\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "LCD monitor On/Off"),
                    (1, "Image quality"),
                    (2, "Flash exposure compensation"),
                    (3, "Menu display"),
                    (4, "Disabled"),
                ]),
            ]),
            info("SetButtonWhenShooting", &[
                Condition(|cx| re!(r"\b(500D|T1i|Kiss X3)\b").is_match(cx.model())),
                PrintMap(&[
                    (0, "Quick control screen"),
                    (1, "Image quality"),
                    (2, "Flash exposure compensation"),
                    (3, "LCD monitor On/Off"),
                    (4, "Menu display"),
                    (5, "Disabled"),
                ]),
            ]),
            info("SetButtonWhenShooting", &[DataCondition(|cx| cx.count == 2), PrintMap(&[])]),
            info("SetButtonWhenShooting", &[PrintMap(&[
                (0, "Normal (disabled)"),
                (1, "White balance"),
                (2, "Image size"),
                (3, "ISO speed"),
                (4, "Picture style"),
                (5, "Record func. + media/folder"),
                (6, "Menu display"),
                (7, "Image playback"),
            ])]),
        ]),
        tag(0x0705, "ManualTv", &[
            Description("Manual Tv/Av For M"),
            PrintMap(&[(0, "Tv=Main/Av=Control"), (1, "Tv=Control/Av=Main")]),
        ]),
        tag(0x0706, "DialDirectionTvAv", &[PrintMap(&[(0, "Normal"), (1, "Reversed")])]),
        tag(0x0707, "AvSettingWithoutLens", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0708, "WBMediaImageSizeSetting", &[PrintMap(&[
            (0, "Rear LCD panel"),
            (1, "LCD monitor"),
            (2, "Off (disable button)"),
        ])]),
        tag(0x0709, "LockMicrophoneButton", &[PrintConvs(&[Conv::Map(&[
            (0, "Protect (hold:record memo)"),
            (1, "Record memo (protect:disable)"),
            (2, "Play memo (hold:record memo)"),
            (3, "Rating (protect/memo:disable)"),
        ])])]),
        tag(0x070a, "ButtonFunctionControlOff", &[PrintMap(&[
            (0, "Normal (enable)"),
            (1, "Disable main, Control, Multi-control"),
        ])]),
        tag(0x070b, "AssignFuncButton", &[PrintMap(&[
            (0, "LCD brightness"),
            (1, "Image quality"),
            (2, "Exposure comp./AEB setting"),
            (3, "Image jump with main dial"),
            (4, "Live view function settings"),
        ])]),
        tag(0x070c, "CustomControls", &[]),
        tag(0x070d, "StartMovieShooting", &[PrintMap(&[(0, "Default (from LV)"), (1, "Quick start (FEL button)")])]),
        tag(0x070e, "FlashButtonFunction", &[PrintMap(&[(0, "Raise built-in flash"), (1, "ISO speed")])]),
        tag(0x070f, "MultiFunctionLock", &[PrintConvs(&[
            Conv::Map(&[
                (0, "Off"),
                (1, "On"),
                (2, "On (quick control dial)"),
                (3, "On (main dial and quick control dial)"),
            ]),
            Conv::Bits(&[(0, "Main dial"), (1, "Quick control dial"), (2, "Multi-controller")]),
        ])]),
        tag(0x0710, "TrashButtonFunction", &[PrintMap(&[
            (0, "Normal (set center AF point)"),
            (1, "Depth-of-field preview"),
        ])]),
        tag(0x0711, "ShutterReleaseWithoutLens", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0712, "ControlRingRotation", &[PrintMap(&[(0, "Normal"), (1, "Reversed")])]),
        tag(0x0713, "FocusRingRotation", &[PrintMap(&[(0, "Normal"), (1, "Reversed")])]),
        tag(0x0714, "RFLensMFFocusRingSensitivity", &[PrintMap(&[
            (0, "Varies With Rotation Speed"),
            (1, "Linked To Rotation Angle"),
        ])]),
        tag(0x0715, "CustomizeDials", &[]),
        tag(0x0718, "SwitchMainAndControlDial", &[PrintMap(DISABLE_ENABLE)]),
        choice(id(0x080b), &[
            info("FocusingScreen", &[
                Condition(|cx| re!(r"\b(40D|50D|60D)\b").is_match(cx.model())),
                PrintMap(&[(0, "Ef-A"), (1, "Ef-D"), (2, "Ef-S")]),
            ]),
            info("FocusingScreen", &[
                Condition(|cx| re!(r"\b5D Mark II\b").is_match(cx.model())),
                PrintMap(&[(0, "Eg-A"), (1, "Eg-D"), (2, "Eg-S")]),
            ]),
            info("FocusingScreen", &[
                Condition(|cx| re!(r"\b6D\b").is_match(cx.model())),
                PrintMap(&[(0, "Eg-A II"), (1, "Eg-D"), (2, "Eg-S")]),
            ]),
            info("FocusingScreen", &[
                Condition(|cx| re!(r"\b7D Mark II\b").is_match(cx.model())),
                PrintMap(&[(0, "Eh-A"), (1, "Eh-S")]),
            ]),
            info("FocusingScreen", &[
                Condition(|cx| re!(r"\b1D X\b").is_match(cx.model())),
                PrintMap(&[(0, "Ec-CV"), (1, "Ec-A,B,D,H,I,L")]),
            ]),
            info("FocusingScreen", &[PrintMap(&[
                (0, "Ec-CIV"),
                (1, "Ec-A,B,C,CII,CIII,D,H,I,L"),
                (2, "Ec-S"),
                (3, "Ec-N,R"),
            ])]),
        ]),
        choice(id(0x080c), &[
            info("TimerLength", &[
                DataCondition(|cx| cx.count == 3),
                Count(3),
                PrintConvs(&[
                    Conv::Func(|v, _| cat!["6 s: ", v]),
                    Conv::Func(|v, _| cat!["16 s: ", v]),
                    Conv::Func(|v, _| cat!["After release: ", v]),
                ]),
                PrintConvInvs(&[
                    Conv::Func(timer_length_print_inv),
                    Conv::Func(timer_length_print_inv),
                    Conv::Func(timer_length_print_inv),
                ]),
            ]),
            info("TimerLength", &[
                Count(4),
                PrintConvs(&[
                    Conv::Map(DISABLE_ENABLE),
                    Conv::Func(|v, _| cat!["6 s: ", v]),
                    Conv::Func(|v, _| cat!["16 s: ", v]),
                    Conv::Func(|v, _| cat!["After release: ", v]),
                ]),
                PrintConvInvs(&[
                    Conv::None,
                    Conv::Func(timer_length_print_inv),
                    Conv::Func(timer_length_print_inv),
                    Conv::Func(timer_length_print_inv),
                ]),
            ]),
        ]),
        tag(0x080d, "ShortReleaseTimeLag", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x080e, "AddAspectRatioInfo", &[PrintMap(&[
            (0, "Off"),
            (1, "6:6"),
            (2, "3:4"),
            (3, "4:5"),
            (4, "6:7"),
            (5, "10:12"),
            (6, "5:7"),
        ])]),
        tag(0x080f, "AddOriginalDecisionData", &[PrintMap(OFF_ON)]),
        tag(0x0810, "LiveViewExposureSimulation", &[PrintMap(&[
            (0, "Disable (LCD auto adjust)"),
            (1, "Enable (simulates exposure)"),
        ])]),
        tag(0x0811, "LCDDisplayAtPowerOn", &[PrintMap(&[(0, "Display"), (1, "Retain power off status")])]),
        tag(0x0812, "MemoAudioQuality", &[PrintMap(&[(0, "High (48 kHz)"), (1, "Low (8 kHz)")])]),
        tag(0x0813, "DefaultEraseOption", &[PrintMap(&[
            (0, "Cancel selected"),
            (1, "Erase selected"),
            (2, "Erase RAW selected"),
            (3, "Erase non-RAW selected"),
        ])]),
        tag(0x0814, "RetractLensOnPowerOff", &[PrintMap(ENABLE_DISABLE)]),
        tag(0x0815, "AddIPTCInformation", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0816, "AudioCompression", &[PrintMap(ENABLE_DISABLE)]),
        tag(0x0817, "SwitchingStillMovie", &[PrintMap(&[
            (0, "Still photo/movie recording"),
            (1, "Silent shutter function switching"),
            (2, "Disable"),
        ])]),
        tag(0x0818, "SmartController", &[
            Count(2),
            PrintConvs(&[
                Conv::Map(&[(0, "Enable"), (1, "Disable vertical only"), (2, "Disable")]),
                Conv::Func(|v, _| cat!["Sensitivity: ", v]),
            ]),
            PrintConvInvs(&[Conv::None, Conv::Func(|v, _| re!("^.* ").replace(v, ""))]),
        ]),
        tag(0x0819, "VerticalSwitchingControls", &[PrintMap(&[(0, "Off"), (1, "On"), (2, "Disable using lock")])]),
    ],
    ..TableDef::new("CanonCustom::Functions2")
};

/// Custom functions for the 20D.
pub static FUNCTIONS_20D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    write: Some(write_canon_custom),
    check: Some(check_canon_custom),
    writable: "int8u",
    tags: &[
        tag(0x0000, "SetFunctionWhenShooting", &[PrintMap(&[
            (0, "Default (no function)"),
            (1, "Change quality"),
            (2, "Change Parameters"),
            (3, "Menu display"),
            (4, "Image replay"),
        ])]),
        tag(0x0001, "LongExposureNoiseReduction", &[PrintMap(OFF_ON)]),
        tag(0x0002, "FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/250 Fixed")])]),
        tag(0x0003, "Shutter-AELock", &[PrintMap(&[
            (0, "AF/AE lock"),
            (1, "AE lock/AF"),
            (2, "AF/AF lock, No AE lock"),
            (3, "AE/AF, No AE lock"),
        ])]),
        tag(0x0004, "AFAssistBeam", &[PrintMap(&[(0, "Emits"), (1, "Does not emit"), (2, "Only ext. flash emits")])]),
        tag(0x0005, "ExposureLevelIncrements", &[PrintMap(&[(0, "1/3 Stop"), (1, "1/2 Stop")])]),
        tag(0x0006, "FlashFiring", &[PrintMap(&[(0, "Fires"), (1, "Does not fire")])]),
        tag(0x0007, "ISOExpansion", &[PrintMap(OFF_ON)]),
        tag(0x0008, "AEBSequenceAutoCancel", &[
            Description("AEB Sequence/Auto Cancel"),
            PrintMap(&[(0, "0,-,+/Enabled"), (1, "0,-,+/Disabled"), (2, "-,0,+/Enabled"), (3, "-,0,+/Disabled")]),
        ]),
        tag(0x0009, "SuperimposedDisplay", &[PrintMap(ON_OFF)]),
        tag(0x000a, "MenuButtonDisplayPosition", &[PrintMap(&[
            (0, "Previous (top if power off)"),
            (1, "Previous"),
            (2, "Top"),
        ])]),
        tag(0x000b, "MirrorLockup", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x000c, "AFPointSelectionMethod", &[PrintMap(&[
            (0, "Normal"),
            (1, "Multi-controller direct"),
            (2, "Quick Control Dial direct"),
        ])]),
        tag(0x000d, "ETTLII", &[Description("E-TTL II"), PrintMap(&[(0, "Evaluative"), (1, "Average")])]),
        tag(0x000e, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
        tag(0x000f, "SafetyShiftInAvOrTv", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0010, "LensAFStopButton", &[PrintMap(&[
            (0, "AF stop"),
            (1, "AF start"),
            (2, "AE lock while metering"),
            (3, "AF point: M -> Auto / Auto -> Ctr."),
            (4, "ONE SHOT <-> AI SERVO"),
            (5, "IS start"),
        ])]),
        tag(0x0011, "AddOriginalDecisionData", &[PrintMap(OFF_ON)]),
    ],
    ..TableDef::new("CanonCustom::Functions20D")
};

/// Custom functions for the 30D.
pub static FUNCTIONS_30D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    write: Some(write_canon_custom),
    check: Some(check_canon_custom),
    writable: "int8u",
    tags: &[
        tag(0x0001, "SetFunctionWhenShooting", &[PrintMap(&[
            (0, "Default (no function)"),
            (1, "Change quality"),
            (2, "Change Picture Style"),
            (3, "Menu display"),
            (4, "Image replay"),
        ])]),
        tag(0x0002, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "On")])]),
        tag(0x0003, "FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/250 Fixed")])]),
        tag(0x0004, "Shutter-AELock", &[PrintMap(&[
            (0, "AF/AE lock"),
            (1, "AE lock/AF"),
            (2, "AF/AF lock, No AE lock"),
            (3, "AE/AF, No AE lock"),
        ])]),
        tag(0x0005, "AFAssistBeam", &[PrintMap(&[(0, "Emits"), (1, "Does not emit"), (2, "Only ext. flash emits")])]),
        tag(0x0006, "ExposureLevelIncrements", &[PrintMap(&[(0, "1/3 Stop"), (1, "1/2 Stop")])]),
        tag(0x0007, "FlashFiring", &[PrintMap(&[(0, "Fires"), (1, "Does not fire")])]),
        tag(0x0008, "ISOExpansion", &[PrintMap(OFF_ON)]),
        tag(0x0009, "AEBSequenceAutoCancel", &[
            Description("AEB Sequence/Auto Cancel"),
            PrintMap(&[(0, "0,-,+/Enabled"), (1, "0,-,+/Disabled"), (2, "-,0,+/Enabled"), (3, "-,0,+/Disabled")]),
        ]),
        tag(0x000a, "SuperimposedDisplay", &[PrintMap(ON_OFF)]),
        tag(0x000b, "MenuButtonDisplayPosition", &[PrintMap(&[
            (0, "Previous (top if power off)"),
            (1, "Previous"),
            (2, "Top"),
        ])]),
        tag(0x000c, "MirrorLockup", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x000d, "AFPointSelectionMethod", &[PrintMap(&[
            (0, "Normal"),
            (1, "Multi-controller direct"),
            (2, "Quick Control Dial direct"),
        ])]),
        tag(0x000e, "ETTLII", &[Description("E-TTL II"), PrintMap(&[(0, "Evaluative"), (1, "Average")])]),
        tag(0x000f, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
        tag(0x0010, "SafetyShiftInAvOrTv", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0011, "MagnifiedView", &[PrintMap(&[(0, "Image playback only"), (1, "Image review and playback")])]),
        tag(0x0012, "LensAFStopButton", &[PrintMap(&[
            (0, "AF stop"),
            (1, "AF start"),
            (2, "AE lock while metering"),
            (3, "AF point: M -> Auto / Auto -> Ctr."),
            (4, "ONE SHOT <-> AI SERVO"),
            (5, "IS start"),
        ])]),
        tag(0x0013, "AddOriginalDecisionData", &[PrintMap(OFF_ON)]),
    ],
    ..TableDef::new("CanonCustom::Functions30D")
};

/// Custom functions for the 350D.
pub static FUNCTIONS_350D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    write: Some(write_canon_custom),
    check: Some(check_canon_custom),
    writable: "int8u",
    tags: &[
        tag(0x0000, "SetButtonCrossKeysFunc", &[PrintMap(&[
            (0, "Normal"),
            (1, "Set: Quality"),
            (2, "Set: Parameter"),
            (3, "Set: Playback"),
            (4, "Cross keys: AF point select"),
        ])]),
        tag(0x0001, "LongExposureNoiseReduction", &[PrintMap(OFF_ON)]),
        tag(0x0002, "FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/200 Fixed")])]),
        tag(0x0003, "Shutter-AELock", &[PrintMap(&[
            (0, "AF/AE lock"),
            (1, "AE lock/AF"),
            (2, "AF/AF lock, No AE lock"),
            (3, "AE/AF, No AE lock"),
        ])]),
        tag(0x0004, "AFAssistBeam", &[PrintMap(&[(0, "Emits"), (1, "Does not emit"), (2, "Only ext. flash emits")])]),
        tag(0x0005, "ExposureLevelIncrements", &[PrintMap(&[(0, "1/3 Stop"), (1, "1/2 Stop")])]),
        tag(0x0006, "MirrorLockup", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0007, "ETTLII", &[Description("E-TTL II"), PrintMap(&[(0, "Evaluative"), (1, "Average")])]),
        tag(0x0008, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
    ],
    ..TableDef::new("CanonCustom::Functions350D")
};

/// Custom functions for the 400D.
pub static FUNCTIONS_400D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    write: Some(write_canon_custom),
    check: Some(check_canon_custom),
    writable: "int8u",
    tags: &[
        tag(0x0000, "SetButtonCrossKeysFunc", &[PrintMap(&[
            (0, "Set: Picture Style"),
            (1, "Set: Quality"),
            (2, "Set: Flash Exposure Comp"),
            (3, "Set: Playback"),
            (4, "Cross keys: AF point select"),
        ])]),
        tag(0x0001, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "On")])]),
        tag(0x0002, "FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/200 Fixed")])]),
        tag(0x0003, "Shutter-AELock", &[PrintMap(&[
            (0, "AF/AE lock"),
            (1, "AE lock/AF"),
            (2, "AF/AF lock, No AE lock"),
            (3, "AE/AF, No AE lock"),
        ])]),
        tag(0x0004, "AFAssistBeam", &[PrintMap(&[(0, "Emits"), (1, "Does not emit"), (2, "Only ext. flash emits")])]),
        tag(0x0005, "ExposureLevelIncrements", &[PrintMap(&[(0, "1/3 Stop"), (1, "1/2 Stop")])]),
        tag(0x0006, "MirrorLockup", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0007, "ETTLII", &[Description("E-TTL II"), PrintMap(&[(0, "Evaluative"), (1, "Average")])]),
        tag(0x0008, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
        tag(0x0009, "MagnifiedView", &[PrintMap(&[(0, "Image playback only"), (1, "Image review and playback")])]),
        tag(0x000a, "LCDDisplayAtPowerOn", &[PrintMap(&[(0, "Display"), (1, "Retain power off status")])]),
    ],
    ..TableDef::new("CanonCustom::Functions400D")
};

/// Custom functions for the 5D.
pub static FUNCTIONS_5D: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    write: Some(write_canon_custom),
    check: Some(check_canon_custom),
    writable: "int8u",
    tags: &[
        tag(0x0000, "FocusingScreen", &[PrintMap(&[(0, "Ee-A"), (1, "Ee-D"), (2, "Ee-S")])]),
        tag(0x0001, "SetFunctionWhenShooting", &[PrintMap(&[
            (0, "Default (no function)"),
            (1, "Change quality"),
            (2, "Change Parameters"),
            (3, "Menu display"),
            (4, "Image replay"),
        ])]),
        tag(0x0002, "LongExposureNoiseReduction", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "On")])]),
        tag(0x0003, "FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/200 Fixed")])]),
        tag(0x0004, "Shutter-AELock", &[PrintMap(&[
            (0, "AF/AE lock"),
            (1, "AE lock/AF"),
            (2, "AF/AF lock, No AE lock"),
            (3, "AE/AF, No AE lock"),
        ])]),
        tag(0x0005, "AFAssistBeam", &[PrintMap(&[(0, "Emits"), (1, "Does not emit")])]),
        tag(0x0006, "ExposureLevelIncrements", &[PrintMap(&[(0, "1/3 Stop"), (1, "1/2 Stop")])]),
        tag(0x0007, "FlashFiring", &[PrintMap(&[(0, "Fires"), (1, "Does not fire")])]),
        tag(0x0008, "ISOExpansion", &[PrintMap(OFF_ON)]),
        tag(0x0009, "AEBSequenceAutoCancel", &[
            Description("AEB Sequence/Auto Cancel"),
            PrintMap(&[(0, "0,-,+/Enabled"), (1, "0,-,+/Disabled"), (2, "-,0,+/Enabled"), (3, "-,0,+/Disabled")]),
        ]),
        tag(0x000a, "SuperimposedDisplay", &[PrintMap(ON_OFF)]),
        tag(0x000b, "MenuButtonDisplayPosition", &[PrintMap(&[
            (0, "Previous (top if power off)"),
            (1, "Previous"),
            (2, "Top"),
        ])]),
        tag(0x000c, "MirrorLockup", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x000d, "AFPointSelectionMethod", &[PrintMap(&[
            (0, "Normal"),
            (1, "Multi-controller direct"),
            (2, "Quick Control Dial direct"),
        ])]),
        tag(0x000e, "ETTLII", &[Description("E-TTL II"), PrintMap(&[(0, "Evaluative"), (1, "Average")])]),
        tag(0x000f, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
        tag(0x0010, "SafetyShiftInAvOrTv", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0011, "AFPointActivationArea", &[PrintMap(&[(0, "Standard"), (1, "Expanded")])]),
        tag(0x0012, "LCDDisplayReturnToShoot", &[PrintMap(&[
            (0, "With Shutter Button only"),
            (1, "Also with * etc."),
        ])]),
        tag(0x0013, "LensAFStopButton", &[PrintMap(&[
            (0, "AF stop"),
            (1, "AF start"),
            (2, "AE lock while metering"),
            (3, "AF point: M -> Auto / Auto -> Ctr."),
            (4, "ONE SHOT <-> AI SERVO"),
            (5, "IS start"),
        ])]),
        tag(0x0014, "AddOriginalDecisionData", &[PrintMap(OFF_ON)]),
    ],
    ..TableDef::new("CanonCustom::Functions5D")
};

/// Custom functions for the D30/D60.
pub static FUNCTIONS_D30: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_custom),
    write: Some(write_canon_custom),
    check: Some(check_canon_custom),
    writable: "int8u",
    tags: &[
        tag(0x0001, "LongExposureNoiseReduction", &[PrintMap(OFF_ON)]),
        tag(0x0002, "Shutter-AELock", &[PrintMap(&[
            (0, "AF/AE lock"),
            (1, "AE lock/AF"),
            (2, "AF/AF lock"),
            (3, "AE+release/AE+AF"),
        ])]),
        tag(0x0003, "MirrorLockup", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x0004, "ExposureLevelIncrements", &[PrintMap(&[(0, "1/2 Stop"), (1, "1/3 Stop")])]),
        tag(0x0005, "AFAssist", &[PrintMap(&[
            (0, "Emits/Fires"),
            (1, "Does not emit/Fires"),
            (2, "Only ext. flash emits/Fires"),
            (3, "Emits/Does not fire"),
        ])]),
        tag(0x0006, "FlashSyncSpeedAv", &[PrintMap(&[(0, "Auto"), (1, "1/200 Fixed")])]),
        tag(0x0007, "AEBSequenceAutoCancel", &[
            Description("AEB Sequence/Auto Cancel"),
            PrintMap(&[(0, "0,-,+/Enabled"), (1, "0,-,+/Disabled"), (2, "-,0,+/Enabled"), (3, "-,0,+/Disabled")]),
        ]),
        tag(0x0008, "ShutterCurtainSync", &[PrintMap(&[(0, "1st-curtain sync"), (1, "2nd-curtain sync")])]),
        tag(0x0009, "LensAFStopButton", &[PrintMap(&[
            (0, "AF Stop"),
            (1, "Operate AF"),
            (2, "Lock AE and start timer"),
        ])]),
        tag(0x000a, "FillFlashAutoReduction", &[PrintMap(ENABLE_DISABLE)]),
        tag(0x000b, "MenuButtonReturn", &[PrintMap(&[(0, "Top"), (1, "Previous (volatile)"), (2, "Previous")])]),
        tag(0x000c, "SetButtonWhenShooting", &[PrintMap(&[
            (0, "Default (no function)"),
            (1, "Image quality"),
            (2, "Change ISO speed"),
            (3, "Change parameters"),
        ])]),
        tag(0x000d, "SensorCleaning", &[PrintMap(DISABLE_ENABLE)]),
        tag(0x000e, "SuperimposedDisplay", &[PrintMap(ON_OFF)]),
        tag(0x000f, "ShutterReleaseNoCFCard", &[
            Description("Shutter Release W/O CF Card"),
            PrintMap(&[(0, "Yes"), (1, "No")]),
        ]),
    ],
    ..TableDef::new("CanonCustom::FunctionsD30")
};

/// 1D personal function values.
pub static PERSONAL_FUNC_VALUES: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "PF1Value", &[]),
        tag(2, "PF2Value", &[]),
        tag(3, "PF3Value", &[]),
        tag(4, "PF4ExposureTimeMin", &[
            RawConv(|v, _| if v > 0 { v.clone() } else { 0.into() }),
            ValueConv(|v, _| exp(-canon_ev(&(v * 4)) * LN_2) * 1000 / 8),
            ValueConvInv(|v, _| canon_ev_inv(&(-ln(v * 8 / 1000) / LN_2)) / 4),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(5, "PF4ExposureTimeMax", &[
            RawConv(|v, _| if v > 0 { v.clone() } else { 0.into() }),
            ValueConv(|v, _| exp(-canon_ev(&(v * 4)) * LN_2) * 1000 / 8),
            ValueConvInv(|v, _| canon_ev_inv(&(-ln(v * 8 / 1000) / LN_2)) / 4),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "PF5ApertureMin", &[
            RawConv(|v, _| if v > 0 { v.clone() } else { 0.into() }),
            ValueConv(|v, _| exp(canon_ev(&(v * 4 - 32)) * LN_2 / 2)),
            ValueConvInv(|v, _| (canon_ev_inv(&(ln(v) * 2 / LN_2)) + 32) / 4),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(7, "PF5ApertureMax", &[
            RawConv(|v, _| if v > 0 { v.clone() } else { 0.into() }),
            ValueConv(|v, _| exp(canon_ev(&(v * 4 - 32)) * LN_2 / 2)),
            ValueConvInv(|v, _| (canon_ev_inv(&(ln(v) * 2 / LN_2)) + 32) / 4),
            PrintConv(|v, _| sprintf!("%.2g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(8, "PF8BracketShots", &[]),
        tag(9, "PF19ShootingSpeedLow", &[]),
        tag(10, "PF19ShootingSpeedHigh", &[]),
        tag(11, "PF20MaxContinousShots", &[]),
        tag(12, "PF23ShutterButtonTime", &[]),
        tag(13, "PF23FELockTime", &[]),
        tag(14, "PF23PostReleaseTime", &[]),
        tag(15, "PF25AEMode", &[]),
        tag(16, "PF25MeteringMode", &[]),
        tag(17, "PF25DriveMode", &[]),
        tag(18, "PF25AFMode", &[]),
        tag(19, "PF25AFPointSel", &[]),
        tag(20, "PF25ImageSize", &[]),
        tag(21, "PF25WBMode", &[]),
        tag(22, "PF25Parameters", &[]),
        tag(23, "PF25ColorMatrix", &[]),
        tag(24, "PF27Value", &[]),
    ],
    ..TableDef::binary_rw("CanonCustom::PersonalFuncValues")
};

/// 1D personal function settings.
pub static PERSONAL_FUNCS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "PF0CustomFuncRegistration", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(2, "PF1DisableShootingModes", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(3, "PF2DisableMeteringModes", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(4, "PF3ManualExposureMetering", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(5, "PF4ExposureTimeLimits", &[PrintConv(|v, _| convert_pfn(v)), PrintConvInv(|v, _| convert_pfn_inv(v))]),
        tag(6, "PF5ApertureLimits", &[PrintConv(|v, _| convert_pfn(v)), PrintConvInv(|v, _| convert_pfn_inv(v))]),
        tag(7, "PF6PresetShootingModes", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(8, "PF7BracketContinuousShoot", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(9, "PF8SetBracketShots", &[PrintConv(|v, _| convert_pfn(v)), PrintConvInv(|v, _| convert_pfn_inv(v))]),
        tag(10, "PF9ChangeBracketSequence", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(11, "PF10RetainProgramShift", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(14, "PF13DrivePriority", &[PrintConv(|v, _| convert_pfn(v)), PrintConvInv(|v, _| convert_pfn_inv(v))]),
        tag(15, "PF14DisableFocusSearch", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(16, "PF15DisableAFAssistBeam", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(17, "PF16AutoFocusPointShoot", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(18, "PF17DisableAFPointSel", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(19, "PF18EnableAutoAFPointSel", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(20, "PF19ContinuousShootSpeed", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(21, "PF20LimitContinousShots", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(22, "PF21EnableQuietOperation", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(24, "PF23SetTimerLengths", &[PrintConv(|v, _| convert_pfn(v)), PrintConvInv(|v, _| convert_pfn_inv(v))]),
        tag(25, "PF24LightLCDDuringBulb", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(26, "PF25DefaultClearSettings", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(27, "PF26ShortenReleaseLag", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(28, "PF27ReverseDialRotation", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(29, "PF28NoQuickDialExpComp", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(30, "PF29QuickDialSwitchOff", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
        tag(31, "PF30EnlargementMode", &[PrintConv(|v, _| convert_pfn(v)), PrintConvInv(|v, _| convert_pfn_inv(v))]),
        tag(32, "PF31OriginalDecisionData", &[
            PrintConv(|v, _| convert_pfn(v)),
            PrintConvInv(|v, _| convert_pfn_inv(v)),
        ]),
    ],
    ..TableDef::binary_rw("CanonCustom::PersonalFuncs")
};

fn usable_shooting_modes_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"(?i)0x([\dA-F]+)").captures(v) { hex(&c[1]) } else { Undef }
}

fn aperture_range_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"([\d.]+)").captures(v) { c[1].clone() } else { 0.into() }
}

fn continuous_shooting_speed_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"(\d+)").captures(v) { c[1].clone() } else { 0.into() }
}

fn timer_length_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"(\d+)$").captures(v) { c[1].clone() } else { 0.into() }
}

/// "3 shots (3 0)"
fn aeb_shot_count(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if inverse {
        return re!(r"\((\d+ \d+)\)").find(v, 1);
    }
    match re!(r"^(\d+)").captures(v) {
        Some(c) => cat![c[1], " shots (", v, ")"],
        None => Undef,
    }
}
