// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Lytro LFP files.

use super::print_date;
use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::formats::exif::{print_exposure_time, print_f_number};
use crate::formats::xmp::xmp_date;
use crate::value::*;

/// Lytro LFP tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Camera"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("CameraFirmware", "FirmwareVersion", &[]),
        key("CameraMake", "Make", &[]),
        key("CameraModel", "Model", &[Description("Camera Model Name")]),
        key("CameraSerialNumber", "SerialNumber", &[]),
        key("DevicesAccelerometerSampleArrayTime", "AccelerometerTime", &[]),
        key("DevicesAccelerometerSampleArrayX", "AccelerometerX", &[]),
        key("DevicesAccelerometerSampleArrayY", "AccelerometerY", &[]),
        key("DevicesAccelerometerSampleArrayZ", "AccelerometerZ", &[]),
        key("DevicesClockZuluTime", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            PrintConv(print_date),
        ]),
        key("DevicesLensFNumber", "FNumber", &[PrintConv(|v, _| print_f_number(v))]),
        key("DevicesLensFocalLength", "FocalLength", &[
            ValueConv(|v, _| v * 1000),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
        ]),
        key("DevicesLensTemperature", "LensTemperature", &[PrintConv(|v, _| sprintf!("%.1f C", v))]),
        key("DevicesSensorIso", "ISO", &[]),
        key("DevicesSensorPixelPitch", "FocalPlaneXResolution", &[ValueConv(|v, _| 25.4 / v / 1000)]),
        key("DevicesSensorSensorSerial", "SensorSerialNumber", &[]),
        key("DevicesShutterFrameExposureDuration", "FrameExposureTime", &[PrintConv(|v, _| print_exposure_time(v))]),
        key("DevicesShutterPixelExposureDuration", "ExposureTime", &[PrintConv(|v, _| print_exposure_time(v))]),
        key("DevicesSocTemperature", "SocTemperature", &[PrintConv(|v, _| sprintf!("%.1f C", v))]),
        key("EmbeddedImage", "", &[Group2("Preview"), Binary]),
        key("ImageLimitExposureBias", "", &[Group2("Image"), PrintConv(|v, _| sprintf!("%+.1f", v))]),
        key("ImageModulationExposureBias", "", &[Group2("Image"), PrintConv(|v, _| sprintf!("%+.1f", v))]),
        key("ImageOrientation", "Orientation", &[Group2("Image"), PrintMap(&[(1, "Horizontal (normal)")])]),
        key("JSONMetadata", "", &[Binary, IsList]),
        key("Type", "CameraType", &[]),
    ],
    ..TableDef::new("Lytro::Main")
};
