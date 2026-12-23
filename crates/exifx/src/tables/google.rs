// SPDX-License-Identifier: GPL-3.0-or-later
//! Google maker notes and XMP tags.

use super::print_date;
use super::def::{key, tag, Data, Namespace, TableDef};
use super::def::Attr::*;
use crate::formats::google::process_hdrp;
use crate::formats::gps::{to_degrees, to_dms, Coord, DmsFormat};
use crate::formats::validate::validate_xmp_date;
use crate::formats::xmp::{base64_data, base64_text, get_lang_info};
use crate::value::*;
use crate::write::xmp::{check_xmp_value, write_xmp};

pub static APP_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("AppInfo", "http://ns.google.com/photos/dd/1.0/appinfo/"),
    tags: &[key("Application", "", &[]), key("ItemURI", "", &[]), key("Version", "", &[])],
    ..TableDef::new("Google AppInfo")
};

pub static EARTH_POSE_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("EarthPose", "http://ns.google.com/photos/dd/1.0/earthpose/"),
    tags: &[
        key("Altitude", "", &[
            Group2("Location"),
            Writable("real"),
            PrintConv(|v, _| cat![v, " m"]),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
        key("Latitude", "", &[
            Group2("Location"),
            Writable("real"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lat))),
        ]),
        key("Longitude", "", &[
            Group2("Location"),
            Writable("real"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
        key("RotationW", "", &[Group2("Location"), Writable("real")]),
        key("RotationX", "", &[Group2("Location"), Writable("real")]),
        key("RotationY", "", &[Group2("Location"), Writable("real")]),
        key("RotationZ", "", &[Group2("Location"), Writable("real")]),
        key("Timestamp", "TimeStamp", &[
            Group2("Time"),
            Writable("integer"),
            Shift("Time"),
            ValueConv(|v, _| unix_time_digits(v / 1000, true, 3)),
            ValueConvInv(|v, _| int(get_unix_time(v, true) * 1000)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("Google EarthPose")
};

pub static POSE_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Pose", "http://ns.google.com/photos/dd/1.0/pose/"),
    tags: &[
        key("PositionX", "", &[Group2("Location"), Writable("real")]),
        key("PositionY", "", &[Group2("Location"), Writable("real")]),
        key("PositionZ", "", &[Group2("Location"), Writable("real")]),
        key("RotationW", "", &[Group2("Location"), Writable("real")]),
        key("RotationX", "", &[Group2("Location"), Writable("real")]),
        key("RotationY", "", &[Group2("Location"), Writable("real")]),
        key("RotationZ", "", &[Group2("Location"), Writable("real")]),
        key("Timestamp", "TimeStamp", &[
            Group2("Time"),
            Writable("integer"),
            Shift("Time"),
            ValueConv(|v, _| unix_time_digits(v / 1000, true, 3)),
            ValueConvInv(|v, _| int(get_unix_time(v, true) * 1000)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("Google Pose")
};

pub static VENDOR_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("VendorInfo", "http://ns.google.com/photos/dd/1.0/vendorinfo/"),
    tags: &[key("Manufacturer", "", &[]), key("Model", "", &[]), key("Notes", "", &[])],
    ..TableDef::new("Google VendorInfo")
};

pub static GOOGLE_DEVICE_DEPTH_MAP_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("DepthMap", "http://ns.google.com/photos/dd/1.0/depthmap/"),
    tags: &[
        key("ConfidenceURI", "", &[]),
        key("DepthURI", "", &[]),
        key("Far", "", &[Writable("real")]),
        key("FocalTable", "", &[]),
        key("FocalTableEntryCount", "", &[Writable("integer")]),
        key("Format", "", &[]),
        key("ItemSemantic", "", &[]),
        key("MeasureType", "", &[]),
        key("Near", "", &[Writable("real")]),
        key("Software", "", &[]),
        key("Units", "", &[]),
    ],
    ..TableDef::new("Google DeviceDepthMap")
};

pub static GOOGLE_DEVICE_IMAGE_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Image", "http://ns.google.com/photos/dd/1.0/image/"),
    tags: &[key("ItemSemantic", "", &[]), key("ItemURI", "", &[])],
    ..TableDef::new("Google DeviceImage")
};

pub static GOOGLE_DEVICE_IMAGING_MODEL_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("ImagingModel", "http://ns.google.com/photos/dd/1.0/imagingmodel/"),
    tags: &[
        key("Distortion", "", &[]),
        key("DistortionCount", "", &[Writable("integer")]),
        key("FocalLengthX", "", &[Writable("real")]),
        key("FocalLengthY", "", &[Writable("real")]),
        key("ImageHeight", "", &[Writable("integer")]),
        key("ImageWidth", "", &[Writable("integer")]),
        key("PixelAspectRatio", "", &[Writable("real")]),
        key("PrincipalPointX", "", &[Writable("real")]),
        key("PrincipalPointY", "", &[Writable("real")]),
        key("Skew", "", &[Writable("real")]),
    ],
    ..TableDef::new("Google DeviceImagingModel")
};

pub static GOOGLE_DEVICE_LIGHT_ESTIMATE_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("LightEstimate", "http://ns.google.com/photos/dd/1.0/lightestimate/"),
    tags: &[
        key("ColorCorrectionB", "", &[Writable("real")]),
        key("ColorCorrectionG", "", &[Writable("real")]),
        key("ColorCorrectionR", "", &[Writable("real")]),
        key("PixelIntensity", "", &[Writable("real")]),
    ],
    ..TableDef::new("Google DeviceLightEstimate")
};

pub static GOOGLE_DEVICE_POINT_CLOUD_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("PointCloud", "http://ns.google.com/photos/dd/1.0/pointcloud/"),
    tags: &[
        key("Metric", "", &[Writable("boolean")]),
        key("PointCloud", "", &[Writable("integer")]),
        key("Points", "", &[]),
    ],
    ..TableDef::new("Google DevicePointCloud")
};

pub static GOOGLE_DEVICE_CAMERA_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Camera", "http://ns.google.com/photos/dd/1.0/camera/"),
    tags: &[
        key("AppInfo", "", &[Struct(&APP_INFO_STRUCT)]),
        key("DepthMap", "", &[Struct(&GOOGLE_DEVICE_DEPTH_MAP_STRUCT)]),
        key("Image", "", &[Struct(&GOOGLE_DEVICE_IMAGE_STRUCT)]),
        key("ImagingModel", "", &[Struct(&GOOGLE_DEVICE_IMAGING_MODEL_STRUCT)]),
        key("LightEstimate", "", &[Struct(&GOOGLE_DEVICE_LIGHT_ESTIMATE_STRUCT)]),
        key("PointCloud", "", &[Struct(&GOOGLE_DEVICE_POINT_CLOUD_STRUCT)]),
        key("Pose", "", &[Struct(&POSE_STRUCT)]),
        key("Trait", "", &[]),
        key("VendorInfo", "", &[Struct(&VENDOR_INFO_STRUCT)]),
    ],
    ..TableDef::new("Google DeviceCamera")
};

pub static GOOGLE_DEVICE_CAMERAS_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Device", "http://ns.google.com/photos/dd/1.0/device/"),
    tags: &[key("Camera", "", &[Struct(&GOOGLE_DEVICE_CAMERA_STRUCT)])],
    ..TableDef::new("Google DeviceCameras")
};

pub static GOOGLE_DEVICE_ITEM_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Item", "http://ns.google.com/photos/dd/1.0/item/"),
    tags: &[
        key("DataURI", "", &[]),
        key("Length", "", &[Writable("integer")]),
        key("Mime", "", &[RawConv(|v, cx| cx.keep("ProcessGoogleTrailer", v))]),
        key("Padding", "", &[Writable("integer")]),
    ],
    ..TableDef::new("Google DeviceItem")
};

pub static GOOGLE_DEVICE_DIRECTORY_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Container", "http://ns.google.com/photos/dd/1.0/container/"),
    tags: &[key("Item", "", &[Struct(&GOOGLE_DEVICE_ITEM_STRUCT)])],
    ..TableDef::new("Google DeviceDirectory")
};

pub static GOOGLE_DEVICE_CONTAINER_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Container", "http://ns.google.com/photos/dd/1.0/container/"),
    tags: &[key("Directory", "", &[List("Seq"), Struct(&GOOGLE_DEVICE_DIRECTORY_STRUCT)])],
    ..TableDef::new("Google DeviceContainer")
};

pub static GOOGLE_DEVICE_PLANE_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Plane", "http://ns.google.com/photos/dd/1.0/plane/"),
    tags: &[
        key("Boundary", "", &[]),
        key("BoundaryVertexCount", "", &[Writable("integer")]),
        key("ExtentX", "", &[Writable("real")]),
        key("ExtentZ", "", &[Writable("real")]),
        key("Pose", "", &[Struct(&POSE_STRUCT)]),
    ],
    ..TableDef::new("Google DevicePlane")
};

pub static GOOGLE_DEVICE_PLANES_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Device", "http://ns.google.com/photos/dd/1.0/device/"),
    tags: &[key("Plane", "", &[Struct(&GOOGLE_DEVICE_PLANE_STRUCT)])],
    ..TableDef::new("Google DevicePlanes")
};

pub static GOOGLE_DEVICE_PROFILE_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Profile", "http://ns.google.com/photos/dd/1.0/profile/"),
    tags: &[key("CameraIndices", "", &[List("Seq"), Writable("integer")]), key("Type", "", &[])],
    ..TableDef::new("Google DeviceProfile")
};

pub static GOOGLE_DEVICE_PROFILES_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("Device", "http://ns.google.com/photos/dd/1.0/device/"),
    tags: &[key("Profile", "", &[Struct(&GOOGLE_DEVICE_PROFILE_STRUCT)])],
    ..TableDef::new("Google DeviceProfiles")
};

/// Google depth-map Device namespace.
pub static DEVICE: TableDef = TableDef {
    groups: ["XMP", "XMP-Device", "Camera"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::New("Device", "http://ns.google.com/photos/dd/1.0/device/"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("AppInfo", "", &[Struct(&APP_INFO_STRUCT)]),
        key("Cameras", "", &[List("Seq"), Struct(&GOOGLE_DEVICE_CAMERAS_STRUCT), FlatName("")]),
        key("Container", "", &[Struct(&GOOGLE_DEVICE_CONTAINER_STRUCT)]),
        key("EarthPos", "", &[Struct(&EARTH_POSE_STRUCT)]),
        key("Planes", "", &[List("Seq"), Struct(&GOOGLE_DEVICE_PLANES_STRUCT), FlatName("")]),
        key("Pose", "", &[Struct(&POSE_STRUCT)]),
        key("Profiles", "", &[List("Seq"), Struct(&GOOGLE_DEVICE_PROFILES_STRUCT), FlatName("")]),
        key("VendorInfo", "", &[Struct(&VENDOR_INFO_STRUCT)]),
    ],
    ..TableDef::new("Google::Device")
};

/// Google audio namespace.
pub static G_AUDIO: TableDef = TableDef {
    groups: ["XMP", "XMP-GAudio", "Audio"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GAudio"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Data", "AudioData", &[ValueConv(|v, _| base64_data(v)), ValueConvInv(|v, _| base64_text(v))]),
        key("Mime", "AudioMimeType", &[]),
    ],
    ..TableDef::new("Google::GAudio")
};

/// Google camera namespace.
pub static G_CAMERA: TableDef = TableDef {
    groups: ["XMP", "XMP-GCamera", "Camera"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GCamera"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("BurstID", "", &[]),
        key("BurstPrimary", "", &[]),
        key("DisableAutoCreation", "", &[List("Bag")]),
        key("DisableSuggestedAction", "", &[List("Bag")]),
        key("HdrPlusMakernote", "HDRPlusMakerNote", &[Binary, Writable("string"), SubTable(&HDR_PLUS_MAKER_NOTE)]),
        key("MicroVideo", "", &[Writable("integer")]),
        key("MicroVideoOffset", "", &[Writable("integer")]),
        key("MicroVideoPresentationTimestampUs", "", &[Writable("integer")]),
        key("MicroVideoVersion", "", &[Writable("integer")]),
        key("MotionPhoto", "", &[Writable("integer")]),
        key("MotionPhotoPresentationTimestampUs", "", &[Writable("integer")]),
        key("MotionPhotoVersion", "", &[Writable("integer")]),
        key("PortraitNote", "", &[]),
        key("PortraitRequest", "", &[Binary, Writable("string"), SubTable(&HDRP_MAKER_NOTE)]),
        key("PortraitVersion", "", &[]),
        key("SpecialTypeID", "", &[List("Bag")]),
        key("hdrp_makernote", "HDRPMakerNote", &[Binary, Writable("string"), SubTable(&HDRP_MAKER_NOTE)]),
        key("shot_log_data", "ShotLogData", &[Binary, Writable("string"), SubTable(&SHOT_LOG_DATA), IsProtobuf]),
    ],
    ..TableDef::new("Google::GCamera")
};

pub static GOOGLE_ITEM_STRUCT: TableDef = TableDef {
    namespace: Namespace::New("GItem", "http://ns.google.com/photos/1.0/container/item/"),
    tags: &[
        key("Label", "", &[]),
        key("Length", "", &[Writable("integer")]),
        key("Mime", "", &[RawConv(|v, cx| cx.keep("ProcessGoogleTrailer", v))]),
        key("Padding", "", &[Writable("integer")]),
        key("Semantic", "", &[]),
        key("URI", "", &[]),
    ],
    ..TableDef::new("Google Item")
};

pub static GOOGLE_DIRECTORY_STRUCT: TableDef = TableDef {
    tags: &[key("Item", "", &[Struct(&GOOGLE_ITEM_STRUCT), NamespaceOf("GContainer")])],
    ..TableDef::new("Google Directory")
};

/// Google container tags NOTE: The namespace prefix used by ExifTool is 'GContainer' instead of 'Container' dueo to a
/// conflict with Google's depth-map Device 'Container' namespace!
pub static G_CONTAINER: TableDef = TableDef {
    groups: ["XMP", "XMP-GContainer", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GContainer"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("Directory", "ContainerDirectory", &[
        List("Seq"),
        Struct(&GOOGLE_DIRECTORY_STRUCT),
        FlatName("Directory"),
    ])],
    ..TableDef::new("Google::GContainer")
};

/// Google creations namespace.
pub static G_CREATIONS: TableDef = TableDef {
    groups: ["XMP", "XMP-GCreations", "Camera"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GCreations"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("CameraBurstID", "", &[]), key("Type", "", &[Avoid])],
    ..TableDef::new("Google::GCreations")
};

/// Google depthmap information.
pub static G_DEPTH: TableDef = TableDef {
    groups: ["XMP", "XMP-GDepth", "Image"],
    namespace: Namespace::Prefix("GDepth"),
    writable: "string",
    priority: Some(0),
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("Confidence", "", &[ValueConv(|v, _| base64_data(v)), ValueConvInv(|v, _| base64_text(v))]),
        key("ConfidenceMime", "", &[]),
        key("Data", "DepthImage", &[ValueConv(|v, _| base64_data(v)), ValueConvInv(|v, _| base64_text(v))]),
        key("Far", "", &[Writable("real")]),
        key("Format", "", &[PrintText(&[("RangeInverse", "RangeInverse"), ("RangeLinear", "RangeLinear")])]),
        key("ImageHeight", "", &[Writable("real")]),
        key("ImageWidth", "", &[Writable("real")]),
        key("Manufacturer", "", &[]),
        key("MeasureType", "", &[PrintText(&[("OpticalAxis", "OpticalAxis"), ("OpticalRay", "OpticalRay")])]),
        key("Mime", "", &[]),
        key("Model", "", &[]),
        key("Near", "", &[Writable("real")]),
        key("Software", "", &[]),
        key("Units", "", &[]),
    ],
    ..TableDef::new("Google::GDepth")
};

/// Google focus namespace.
pub static G_FOCUS: TableDef = TableDef {
    groups: ["XMP", "XMP-GFocus", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GFocus"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("BlurAtInfinity", "", &[Writable("real")]),
        key("FocalDistance", "", &[Writable("real")]),
        key("FocalPointX", "", &[Writable("real")]),
        key("FocalPointY", "", &[Writable("real")]),
    ],
    ..TableDef::new("Google::GFocus")
};

/// Google image namespace.
pub static G_IMAGE: TableDef = TableDef {
    groups: ["XMP", "XMP-GImage", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GImage"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Data", "ImageData", &[ValueConv(|v, _| base64_data(v)), ValueConvInv(|v, _| base64_text(v))]),
        key("Mime", "ImageMimeType", &[]),
    ],
    ..TableDef::new("Google::GImage")
};

/// Google panorama namespace properties.
pub static G_PANO: TableDef = TableDef {
    groups: ["XMP", "XMP-GPano", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GPano"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("CaptureSoftware", "", &[]),
        key("CroppedAreaImageHeightPixels", "", &[Writable("real")]),
        key("CroppedAreaImageWidthPixels", "", &[Writable("real")]),
        key("CroppedAreaLeftPixels", "", &[Writable("real")]),
        key("CroppedAreaTopPixels", "", &[Writable("real")]),
        key("ExposureLockUsed", "", &[Writable("boolean")]),
        key("FirstPhotoDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("FullPanoHeightPixels", "", &[Writable("real")]),
        key("FullPanoWidthPixels", "", &[Writable("real")]),
        key("InitialCameraDolly", "", &[Writable("real")]),
        key("InitialHorizontalFOVDegrees", "", &[Writable("real")]),
        key("InitialVerticalFOVDegrees", "", &[Writable("real")]),
        key("InitialViewHeadingDegrees", "", &[Writable("real")]),
        key("InitialViewPitchDegrees", "", &[Writable("real")]),
        key("InitialViewRollDegrees", "", &[Writable("real")]),
        key("LargestValidInteriorRectHeight", "", &[Writable("real")]),
        key("LargestValidInteriorRectLeft", "", &[Writable("real")]),
        key("LargestValidInteriorRectTop", "", &[Writable("real")]),
        key("LargestValidInteriorRectWidth", "", &[Writable("real")]),
        key("LastPhotoDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("PoseHeadingDegrees", "", &[Writable("real")]),
        key("PosePitchDegrees", "", &[Writable("real")]),
        key("PoseRollDegrees", "", &[Writable("real")]),
        key("ProjectionType", "", &[]),
        key("SourcePhotosCount", "", &[Writable("integer")]),
        key("StitchingSoftware", "", &[]),
        key("UsePanoramaViewer", "", &[Writable("boolean")]),
    ],
    ..TableDef::new("Google::GPano")
};

/// Google Spherical Images namespace.
pub static G_SPHERICAL: TableDef = TableDef {
    groups: ["XMP", "XMP-GSpherical", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GSpherical"),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "GSpherical",
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("CroppedAreaImageHeightPixels", "", &[Writable("integer")]),
        key("CroppedAreaImageWidthPixels", "", &[Writable("integer")]),
        key("CroppedAreaLeftPixels", "", &[Writable("integer")]),
        key("CroppedAreaTopPixels", "", &[Writable("integer")]),
        key("FullPanoHeightPixels", "", &[Writable("integer")]),
        key("FullPanoWidthPixels", "", &[Writable("integer")]),
        key("InitialViewHeadingDegrees", "", &[Writable("real")]),
        key("InitialViewPitchDegrees", "", &[Writable("real")]),
        key("InitialViewRollDegrees", "", &[Writable("real")]),
        key("ProjectionType", "", &[]),
        key("SourceCount", "", &[Writable("integer")]),
        key("Spherical", "", &[Writable("boolean")]),
        key("StereoMode", "", &[]),
        key("Stitched", "", &[Writable("boolean")]),
        key("StitchingSoftware", "", &[]),
        key("Timestamp", "TimeStamp", &[
            Group2("Time"),
            Writable("integer"),
            Shift("Time"),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::new("Google::GSpherical")
};

pub static HDRP_MAKER_NOTE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_hdrp),
    tag_prefix: Some(""),
    tags: &[
        key("Finished image", "FinishedImage", &[Binary]),
        key("GoudaRequest", "GoudaRequestText", &[Binary]),
        key("InitParams", "InitParamsText", &[Binary]),
        key("Logging metadata", "LoggingMetadataText", &[Binary]),
        key("Merged image", "MergedImage", &[Binary]),
        key("Payload frame", "PayloadFrame", &[Binary]),
        key("Payload metadata", "PayloadMetadataText", &[Binary]),
        key("ProcessingNotes", "", &[]),
        key("Rectiface", "RectifaceText", &[Binary]),
        key("ShotLogData", "ShotLogDataText", &[Binary]),
        key("ShotParams", "ShotParamsText", &[Binary]),
        key("StaticMetadata", "StaticMetadataText", &[Binary]),
        key("Summary", "SummaryText", &[Binary]),
        key("Time log", "TimeLogText", &[Binary]),
        key("Unused logging metadata", "UnusedLoggingMetadata", &[Binary]),
    ],
    ..TableDef::new("Google::HDRPMakerNote")
};

/// DHRP maker notes.
pub static HDR_PLUS_MAKER_NOTE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_hdrp),
    tag_prefix: Some("HDRPlusMakerNote"),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("str"))]))],
    tags: &[
        tag(0x0002, "TimeLogText", &[Binary]),
        tag(0x0003, "SummaryText", &[Binary]),
        key("1-1", "ImageName", &[]),
        key("1-2", "ImageData", &[Binary, Format("undef")]),
        key("12-1", "DeviceMake", &[Group2("Device")]),
        key("12-10", "AppVersion", &[Group2("Device")]),
        key("12-12-1", "ExposureTimeMin", &[Group2("Camera"), Format("float"), ValueConv(|v, _| v / 1000)]),
        key("12-12-2", "ExposureTimeMax", &[Group2("Camera"), Format("float"), ValueConv(|v, _| v / 1000)]),
        key("12-13-1", "ISOMin", &[Group2("Camera"), Format("float")]),
        key("12-13-2", "ISOMax", &[Group2("Camera"), Format("float")]),
        key("12-14", "MaxAnalogISO", &[Group2("Camera"), Format("float")]),
        key("12-2", "DeviceModel", &[Group2("Device")]),
        key("12-3", "DeviceCodename", &[Group2("Device")]),
        key("12-4", "DeviceHardwareRevision", &[Group2("Device")]),
        key("12-6", "HDRPSoftware", &[Group2("Device")]),
        key("12-7", "AndroidRelease", &[Group2("Device")]),
        key("12-8", "SoftwareDate", &[
            Group2("Time"),
            Format("unsigned"),
            ValueConv(|v, _| unix_time_digits(v / 1000, true, 3)),
            PrintConv(print_date),
        ]),
        key("12-9", "Application", &[Group2("Device")]),
        key("9-3", "FrameCount", &[Format("unsigned")]),
        key("9-36-1", "CreateDate", &[
            Group2("Time"),
            Priority(0),
            Format("unsigned"),
            ValueConv(|v, _| unix_time(v, true)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Google::HDRPlusMakerNote")
};

pub static PORTRAIT_REQ: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_hdrp),
    tag_prefix: Some(""),
    tags: &[],
    ..TableDef::new("Google::PortraitReq")
};

pub static SHOT_LOG_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_hdrp),
    tag_prefix: Some("ShotLogData"),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("str"))]))],
    tags: &[
        tag(0x0002, "MeteringFrameCount", &[Format("unsigned")]),
        tag(0x0003, "OriginalPayloadFrameCount", &[Format("unsigned")]),
    ],
    ..TableDef::new("Google::ShotLogData")
};
