// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Garmin FIT files.

use super::print_date;
use super::def::{key, tag, Data, Names, TableDef};
use super::def::Attr::*;
use crate::formats::gps::{to_dms, DmsFormat};
use crate::value::*;

pub static AAD_ACCEL_FEATURES: TableDef = TableDef {
    groups: ["Garmin", "AADAccelFeatures", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Time", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "EnergyTotal", &[]),
        tag(2, "ZeroCrossCnt", &[]),
        tag(3, "Instance", &[]),
        tag(4, "TimeAboveThreshold", &[ValueConv(|v, _| v / 25), PrintConv(|v, _| cat![v, " s"])]),
    ],
    ..TableDef::new("Garmin::AADAccelFeatures")
};

pub static ACCELEROMETER_DATA: TableDef = TableDef {
    groups: ["Garmin", "AccelData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "SampleTimeOffset", &[]),
        tag(2, "AccelX", &[]),
        tag(3, "AccelY", &[]),
        tag(4, "AccelZ", &[]),
        tag(5, "CalibratedAccelX", &[]),
        tag(6, "CalibratedAccelY", &[]),
        tag(7, "CalibratedAccelZ", &[]),
        tag(8, "CompressedCalibratedAccelX", &[]),
        tag(9, "CompressedCalibratedAccelY", &[]),
        tag(10, "CompressedCalibratedAccelZ", &[]),
    ],
    ..TableDef::new("Garmin::AccelerometerData")
};

pub static ACTIVITY_ENUM: Names = &[(0, "Manual"), (1, "Auto Multi Sport")];

pub static EVENT_ENUM: Names = &[
    (0, "Timer"),
    (3, "Workout"),
    (4, "Workout Step"),
    (5, "Power Down"),
    (6, "Power Up"),
    (7, "Off Course"),
    (8, "Session"),
    (9, "Lap"),
    (10, "Course Point"),
    (11, "Battery"),
    (12, "Virtual Partner Pace"),
    (13, "HR High Alert"),
    (14, "HR Low Alert"),
    (15, "Speed High Alert"),
    (16, "Speed Low Alert"),
    (17, "Cad High Alert"),
    (18, "Cad Low Alert"),
    (19, "Power High Alert"),
    (20, "Power Low Alert"),
    (21, "Recovery HR"),
    (22, "Battery Low"),
    (23, "Time Duration Alert"),
    (24, "Distance Duration Alert"),
    (25, "Calorie Duration Alert"),
    (26, "Activity"),
    (27, "Fitness Equipment"),
    (28, "Length"),
    (32, "User Marker"),
    (33, "Sport Point"),
    (36, "Calibration"),
    (39, "Performance Condition Alert"),
    (42, "Front Gear Change"),
    (43, "Rear Gear Change"),
    (44, "Rider Position Change"),
    (45, "Elev High Alert"),
    (46, "Elev Low Alert"),
    (47, "Comm Timeout"),
    (54, "Auto Activity Detect"),
    (56, "Dive Alert"),
    (57, "Dive Gas Switched"),
    (71, "Tank Pressure Reserve"),
    (72, "Tank Pressure Critical"),
    (73, "Tank Lost"),
    (74, "Sleep Event"),
    (75, "Radar Threat Alert"),
    (76, "Tank Battery Low"),
    (81, "Tank Pod Connected"),
    (82, "Tank Pod Disconnected"),
];

pub static EVENT_TYPE: Names = &[
    (0, "Start"),
    (1, "Stop"),
    (2, "Consecutive Depreciated"),
    (3, "Marker"),
    (4, "Stop All"),
    (5, "Begin Depreciated"),
    (6, "End Depreciated"),
    (7, "End All Depreciated"),
    (8, "Stop Disable"),
    (9, "Stop Disable All"),
];

pub static ACTIVITY: TableDef = TableDef {
    groups: ["Garmin", "Activity", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TotalTimerTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "NumSessions", &[]),
        tag(2, "ActivityType", &[PrintMap(ACTIVITY_ENUM)]),
        tag(3, "Event", &[PrintMap(EVENT_ENUM)]),
        tag(4, "EventType", &[PrintMap(EVENT_TYPE)]),
        tag(5, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(6, "EventGroup", &[]),
    ],
    ..TableDef::new("Garmin::Activity")
};

pub static SPORT_ENUM: Names = &[
    (0, "Generic"),
    (1, "Running"),
    (2, "Cycling"),
    (3, "Transition"),
    (4, "Fitness Equipment"),
    (5, "Swimming"),
    (6, "Basketball"),
    (7, "Soccer"),
    (8, "Tennis"),
    (9, "American Football"),
    (10, "Training"),
    (11, "Walking"),
    (12, "Cross Country Skiing"),
    (13, "Alpine Skiing"),
    (14, "Snowboarding"),
    (15, "Rowing"),
    (16, "Mountaineering"),
    (17, "Hiking"),
    (18, "Multisport"),
    (19, "Paddling"),
    (20, "Flying"),
    (21, "E Biking"),
    (22, "Motorcycling"),
    (23, "Boating"),
    (24, "Driving"),
    (25, "Golf"),
    (26, "Hang Gliding"),
    (27, "Horseback Riding"),
    (28, "Hunting"),
    (29, "Fishing"),
    (30, "Inline Skating"),
    (31, "Rock Climbing"),
    (32, "Sailing"),
    (33, "Ice Skating"),
    (34, "Sky Diving"),
    (35, "Snowshoeing"),
    (36, "Snowmobiling"),
    (37, "Stand Up Paddleboarding"),
    (38, "Surfing"),
    (39, "Wakeboarding"),
    (40, "Water Skiing"),
    (41, "Kayaking"),
    (42, "Rafting"),
    (43, "Windsurfing"),
    (44, "Kitesurfing"),
    (45, "Tactical"),
    (46, "Jumpmaster"),
    (47, "Boxing"),
    (48, "Floor Climbing"),
    (49, "Baseball"),
    (53, "Diving"),
    (56, "Shooting"),
    (58, "Winter Sport"),
    (59, "Grinding"),
    (62, "Hiit"),
    (63, "Video Gaming"),
    (64, "Racket"),
    (65, "Wheelchair Push Walk"),
    (66, "Wheelchair Push Run"),
    (67, "Meditation"),
    (68, "Para Sport"),
    (69, "Disc Golf"),
    (70, "Team Sport"),
    (71, "Cricket"),
    (72, "Rugby"),
    (73, "Hockey"),
    (74, "Lacrosse"),
    (75, "Volleyball"),
    (76, "Water Tubing"),
    (77, "Wakesurfing"),
    (78, "Water Sport"),
    (79, "Archery"),
    (80, "Mixed Martial Arts"),
    (81, "Motor Sports"),
    (82, "Snorkeling"),
    (83, "Dance"),
    (84, "Jump Rope"),
    (85, "Pool Apnea"),
    (86, "Mobility"),
    (87, "Geocaching"),
    (88, "Canoeing"),
    (254, "All"),
];

pub static BENEFIT: Names = &[
    (0, "No Benefit"),
    (1, "Recovery"),
    (2, "Base"),
    (3, "Tempo"),
    (4, "Threshold"),
    (5, "VO2 Max"),
    (6, "Anaerobic"),
    (7, "Sprint"),
];

pub static ACTIVITY_METRICS: TableDef = TableDef {
    groups: ["Garmin", "ActivityMetrics", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "NewHRMax", &[]),
        tag(4, "AerobicTrainingEffect", &[ValueConv(|v, _| v / 10)]),
        tag(7, "VO2Max", &[ValueConv(|v, _| v / 18724.57143), PrintConv(|v, _| cat![v, " ml/kg/min"])]),
        tag(9, "RecoveryTime", &[PrintConv(|v, _| cat![v, " min"])]),
        tag(11, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(14, "Lthr", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(15, "Ltpower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(16, "Ltspeed", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " km/h"])]),
        tag(17, "EndingPerformanceCondition", &[]),
        tag(20, "AnaerobicTrainingEffect", &[ValueConv(|v, _| v / 10)]),
        tag(25, "EndingBodyBattery", &[]),
        tag(29, "FirstVO2Max", &[ValueConv(|v, _| v / 18724.57143), PrintConv(|v, _| cat![v, " ml/kg/min"])]),
        tag(41, "PrimaryBenefit", &[PrintMap(BENEFIT)]),
        tag(48, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(50, "EndingPotential", &[]),
        tag(60, "TotalAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(61, "TotalDescent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(62, "AveragePower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(63, "AverageHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
    ],
    ..TableDef::new("Garmin::ActivityMetrics")
};

pub static ALARM_REPEAT: Names = &[
    (0, "Mon"),
    (1, "Tue"),
    (2, "Wed"),
    (3, "Thu"),
    (4, "Fri"),
    (5, "Sat"),
    (6, "Sun"),
    (7, "Once"),
];

pub static SWITCH: Names = &[(0, "Off"), (1, "On"), (2, "Auto")];

pub static SOUND_AND_VIBE: Names = &[(0, "Off"), (1, "Tone"), (2, "Vibration"), (3, "Tone And Vibe")];

/// Undocumented enumerated types.
pub static ALARM_LABEL: Names = &[
    (0, "None"),
    (1, "Wake Up"),
    (2, "Workout"),
    (3, "Reminder"),
    (4, "Appointment"),
    (5, "Training"),
    (6, "Class"),
    (7, "Meditate"),
    (8, "Bedtime"),
];

pub static ALARM_SETTINGS: TableDef = TableDef {
    groups: ["Garmin", "AlarmSettings", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Time", &[PrintConv(|v, _| cat![v, " min"])]),
        tag(1, "Repeat", &[PrintBits(ALARM_REPEAT)]),
        tag(2, "Enabled", &[PrintMap(SWITCH)]),
        tag(3, "Sound", &[PrintMap(SOUND_AND_VIBE)]),
        tag(4, "Backlight", &[PrintMap(SWITCH)]),
        tag(5, "TimeCreated", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(8, "Label", &[PrintMap(ALARM_LABEL)]),
        tag(11, "TimeUpdated", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Garmin::AlarmSettings")
};

pub static ALERT_METRIC: Names = &[
    (0, "time"),
    (1, "Distance"),
    (2, "Calories"),
    (3, "Ascent"),
    (4, "Descent"),
    (5, "Reps"),
    (7, "Smart"),
    (8, "Pacing"),
];

pub static ALERT: TableDef = TableDef {
    groups: ["Garmin", "Alert", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "Metric", &[PrintMap(ALERT_METRIC)]),
        tag(2, "Value", &[]),
        tag(3, "Status", &[PrintMap(SWITCH)]),
        tag(4, "Message", &[]),
        tag(5, "Repeat", &[PrintMap(SWITCH)]),
    ],
    ..TableDef::new("Garmin::Alert")
};

pub static ANT_CHANNEL_ID: TableDef = TableDef {
    groups: ["Garmin", "AntChannelID", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ChannelNumber", &[]),
        tag(1, "DeviceType", &[]),
        tag(2, "DeviceNumber", &[]),
        tag(3, "TransmissionType", &[]),
        tag(4, "DeviceIndex", &[]),
    ],
    ..TableDef::new("Garmin::AntChannelID")
};

pub static ANT_RX: TableDef = TableDef {
    groups: ["Garmin", "AntRx", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "FractionalTimeStamp", &[ValueConv(|v, _| v / 32768), PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "MesgID", &[]),
        tag(2, "MesgData", &[]),
        tag(3, "ChannelNumber", &[]),
        tag(4, "Data", &[]),
    ],
    ..TableDef::new("Garmin::AntRx")
};

pub static ANT_TX: TableDef = TableDef {
    groups: ["Garmin", "AntTx", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "FractionalTimeStamp", &[ValueConv(|v, _| v / 32768), PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "MesgID", &[]),
        tag(2, "MesgData", &[]),
        tag(3, "ChannelNumber", &[]),
        tag(4, "Data", &[]),
    ],
    ..TableDef::new("Garmin::AntTx")
};

pub static AVIATION_ATTITUDE: TableDef = TableDef {
    groups: ["Garmin", "AviationAttitude", "Location"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "SystemTime", &[]),
        tag(2, "Pitch", &[]),
        tag(3, "Roll", &[]),
        tag(4, "AccelLateral", &[]),
        tag(5, "AccelNormal", &[]),
        tag(6, "TurnRate", &[]),
        tag(7, "Stage", &[]),
        tag(8, "AttitudeStageComplete", &[]),
        tag(9, "Track", &[]),
        tag(10, "Validity", &[]),
    ],
    ..TableDef::new("Garmin::AviationAttitude")
};

pub static BAROMETER_DATA: TableDef = TableDef {
    groups: ["Garmin", "Barometer", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "SampleTimeOffset", &[]),
        tag(2, "BaroPres", &[]),
    ],
    ..TableDef::new("Garmin::BarometerData")
};

pub static BEAT_INTERVALS: TableDef = TableDef {
    groups: ["Garmin", "BeatIntervals", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]), tag(1, "Time", &[])],
    ..TableDef::new("Garmin::BeatIntervals")
};

pub static YES_NO: Names = &[(0, "No"), (1, "Yes")];

pub static BEST_EFFORT: TableDef = TableDef {
    groups: ["Garmin", "BestEffort", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(2, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(3, "Time", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(4, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(5, "PersonalRecord", &[PrintMap(YES_NO)]),
    ],
    ..TableDef::new("Garmin::BestEffort")
};

pub static SUB_SPORT: Names = &[
    (0, "Generic"),
    (1, "Treadmill"),
    (2, "Street"),
    (3, "Trail"),
    (4, "Track"),
    (5, "Spin"),
    (6, "Indoor Cycling"),
    (7, "Road"),
    (8, "Mountain"),
    (9, "Downhill"),
    (10, "Recumbent"),
    (11, "Cyclocross"),
    (12, "Hand Cycling"),
    (13, "Track Cycling"),
    (14, "Indoor Rowing"),
    (15, "Elliptical"),
    (16, "Stair Climbing"),
    (17, "Lap Swimming"),
    (18, "Open Water"),
    (19, "Flexibility Training"),
    (20, "Strength Training"),
    (21, "Warm Up"),
    (22, "Match"),
    (23, "Exercise"),
    (24, "Challenge"),
    (25, "Indoor Skiing"),
    (26, "Cardio Training"),
    (27, "Indoor Walking"),
    (28, "E-Bike Fitness"),
    (29, "Bmx"),
    (30, "Casual Walking"),
    (31, "Speed Walking"),
    (32, "Bike To Run Transition"),
    (33, "Run To Bike Transition"),
    (34, "Swim To Bike Transition"),
    (35, "Atv"),
    (36, "Motocross"),
    (37, "Backcountry"),
    (38, "Resort"),
    (39, "Rc Drone"),
    (40, "Wingsuit"),
    (41, "Whitewater"),
    (42, "Skate Skiing"),
    (43, "Yoga"),
    (44, "Pilates"),
    (45, "Indoor Running"),
    (46, "Gravel Cycling"),
    (47, "E-Bike Mountain"),
    (48, "Commuting"),
    (49, "Mixed Surface"),
    (50, "Navigate"),
    (51, "Track Me"),
    (52, "Map"),
    (53, "Single Gas Diving"),
    (54, "Multi Gas Diving"),
    (55, "Gauge Diving"),
    (56, "Apnea Diving"),
    (57, "Apnea Hunting"),
    (58, "Virtual Activity"),
    (59, "Obstacle"),
    (62, "Breathing"),
    (63, "CCR Diving"),
    (65, "Sail Race"),
    (66, "Expedition"),
    (67, "Ultra"),
    (68, "Indoor Climbing"),
    (69, "Bouldering"),
    (70, "Hiit"),
    (71, "Indoor Grinding"),
    (72, "Hunting With Dogs"),
    (73, "Amrap"),
    (74, "Emom"),
    (75, "Tabata"),
    (77, "Esport"),
    (78, "Triathlon"),
    (79, "Duathlon"),
    (80, "Brick"),
    (81, "Swim Run"),
    (82, "Adventure Race"),
    (83, "Trucker Workout"),
    (84, "Pickleball"),
    (85, "Padel"),
    (86, "Indoor Wheelchair Walk"),
    (87, "Indoor Wheelchair Run"),
    (88, "Indoor Hand Cycling"),
    (90, "Field"),
    (91, "Ice"),
    (92, "Ultimate"),
    (93, "Platform"),
    (94, "Squash"),
    (95, "Badminton"),
    (96, "Racquetball"),
    (97, "Table Tennis"),
    (98, "Overland"),
    (99, "Trolling Motor"),
    (110, "Fly Canopy"),
    (111, "Fly Paraglide"),
    (112, "Fly Paramotor"),
    (113, "Fly Pressurized"),
    (114, "Fly Navigate"),
    (115, "Fly Timer"),
    (116, "Fly Altimeter"),
    (117, "Fly Wx"),
    (118, "Fly Vfr"),
    (119, "Fly Ifr"),
    (121, "Dynamic Apnea"),
    (123, "Enduro"),
    (124, "Rucking"),
    (125, "Rally"),
    (126, "Pool Triathlon"),
    (127, "E-Bike Enduro"),
    (254, "All"),
];

pub static BIKE_PROFILE: TableDef = TableDef {
    groups: ["Garmin", "BikeProfile", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "BikeProfileName", &[]),
        tag(1, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(2, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(3, "Odometer", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "BikeSpdAntID", &[]),
        tag(5, "BikeCadAntID", &[]),
        tag(6, "BikeSpdcadAntID", &[]),
        tag(7, "BikePowerAntID", &[]),
        tag(8, "CustomWheelsize", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(9, "AutoWheelsize", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(10, "BikeWeight", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " kg"])]),
        tag(11, "PowerCalFactor", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " %"])]),
        tag(12, "AutoWheelCal", &[]),
        tag(13, "AutoPowerZero", &[]),
        tag(14, "ID", &[]),
        tag(15, "SpdEnabled", &[]),
        tag(16, "CadEnabled", &[]),
        tag(17, "SpdcadEnabled", &[]),
        tag(18, "PowerEnabled", &[]),
        tag(19, "CrankLength", &[ValueConv(|v, _| v / 2 - -110), PrintConv(|v, _| cat![v, " mm"])]),
        tag(20, "Enabled", &[]),
        tag(21, "BikeSpdAntIDTransType", &[]),
        tag(22, "BikeCadAntIDTransType", &[]),
        tag(23, "BikeSpdcadAntIDTransType", &[]),
        tag(24, "BikePowerAntIDTransType", &[]),
        tag(37, "OdometerRollover", &[]),
        tag(38, "FrontGearNum", &[]),
        tag(39, "FrontGear", &[]),
        tag(40, "RearGearNum", &[]),
        tag(41, "RearGear", &[]),
        tag(44, "ShimanoDi2Enabled", &[]),
    ],
    ..TableDef::new("Garmin::BikeProfile")
};

pub static HR_TYPE: Names = &[(0, "Normal"), (1, "Irregular")];

pub static BP_STATUS: Names = &[
    (0, "No Error"),
    (1, "Error Incomplete Data"),
    (2, "Error No Measurement"),
    (3, "Error Data Out Of Range"),
    (4, "Error Irregular Heart Rate"),
];

pub static BLOOD_PRESSURE: TableDef = TableDef {
    groups: ["Garmin", "BloodPress", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "SystolicPressure", &[PrintConv(|v, _| cat![v, " mmHg"])]),
        tag(1, "DiastolicPressure", &[PrintConv(|v, _| cat![v, " mmHg"])]),
        tag(2, "MeanArterialPressure", &[PrintConv(|v, _| cat![v, " mmHg"])]),
        tag(3, "Map_3SampleMean", &[PrintConv(|v, _| cat![v, " mmHg"])]),
        tag(4, "MapMorningValues", &[PrintConv(|v, _| cat![v, " mmHg"])]),
        tag(5, "MapEveningValues", &[PrintConv(|v, _| cat![v, " mmHg"])]),
        tag(6, "HeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(7, "HeartRateType", &[PrintMap(HR_TYPE)]),
        tag(8, "Status", &[PrintMap(BP_STATUS)]),
        tag(9, "UserProfileIndex", &[]),
    ],
    ..TableDef::new("Garmin::BloodPressure")
};

pub static EPO_CPE_STATUS: Names = &[(0, "Expired"), (1, "Current")];

pub static CPE_STATUS: TableDef = TableDef {
    groups: ["Garmin", "CPEStatus", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Status", &[PrintMap(EPO_CPE_STATUS)]),
        tag(1, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(2, "EndTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Garmin::CPEStatus")
};

pub static CADENCE_ZONE: TableDef = TableDef {
    groups: ["Garmin", "CadenceZone", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "HighValue", &[PrintConv(|v, _| cat![v, " rpm"])]), tag(1, "CadenceZoneName", &[])],
    ..TableDef::new("Garmin::CadenceZone")
};

pub static CAMERA_EVENT_TYPE: Names = &[
    (0, "Video Start"),
    (1, "Video Split"),
    (2, "Video End"),
    (3, "Photo Taken"),
    (4, "Video Second Stream Start"),
    (5, "Video Second Stream Split"),
    (6, "Video Second Stream End"),
    (7, "Video Split Start"),
    (8, "Video Second Stream Split Start"),
    (11, "Video Pause"),
    (12, "Video Second Stream Pause"),
    (13, "Video Resume"),
    (14, "Video Second Stream Resume"),
];

pub static CAMERA_ORIENTATION_TYPE: Names = &[
    (0, "Camera Orientation 0"),
    (1, "Camera Orientation 90"),
    (2, "Camera Orientation 180"),
    (3, "Camera Orientation 270"),
];

pub static CAMERA_EVENT: TableDef = TableDef {
    groups: ["Garmin", "CameraEvent", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "CameraEventType", &[PrintMap(CAMERA_EVENT_TYPE)]),
        tag(2, "CameraFileUUID", &[]),
        tag(3, "CameraOrientation", &[PrintMap(CAMERA_ORIENTATION_TYPE)]),
    ],
    ..TableDef::new("Garmin::CameraEvent")
};

pub static WORKOUT_CAPABILITIES: Names = &[
    (0, "Interval"),
    (1, "Custom"),
    (2, "Fitness Equipment"),
    (3, "Firstbeat"),
    (4, "New Leaf"),
    (5, "Tcx"),
    (7, "Speed"),
    (8, "Heart Rate"),
    (9, "Distance"),
    (10, "Cadence"),
    (11, "Power"),
    (12, "Grade"),
    (13, "Resistance"),
    (14, "Protected"),
];

pub static CONNECTIVITY_CAPABILITIES: Names = &[
    (0, "Bluetooth"),
    (1, "Bluetooth Le"),
    (2, "Ant"),
    (3, "Activity Upload"),
    (4, "Course Download"),
    (5, "Workout Download"),
    (6, "Live Track"),
    (7, "Weather Conditions"),
    (8, "Weather Alerts"),
    (9, "GPS Ephemeris Download"),
    (10, "Explicit Archive"),
    (11, "Setup Incomplete"),
    (12, "Continue Sync After Software Update"),
    (13, "Connect IQ App Download"),
    (14, "Golf Course Download"),
    (15, "Device Initiates Sync"),
    (16, "Connect IQ Watch App Download"),
    (17, "Connect IQ Widget Download"),
    (18, "Connect IQ Watch Face Download"),
    (19, "Connect IQ Data Field Download"),
    (20, "Connect IQ App Managment"),
    (21, "Swing Sensor"),
    (22, "Swing Sensor Remote"),
    (23, "Incident Detection"),
    (24, "Audio Prompts"),
    (25, "Wifi Verification"),
    (26, "True Up"),
    (27, "Find My Watch"),
    (28, "Remote Manual Sync"),
    (29, "Live Track Auto Start"),
    (30, "Live Track Messaging"),
    (31, "Instant Input"),
];

pub static CAPABILITIES: TableDef = TableDef {
    groups: ["Garmin", "Capabilities", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Languages", &[]),
        tag(1, "Sports", &[]),
        tag(21, "WorkoutsSupported", &[PrintBits(WORKOUT_CAPABILITIES)]),
        tag(23, "ConnectivitySupported", &[PrintBits(CONNECTIVITY_CAPABILITIES)]),
    ],
    ..TableDef::new("Garmin::Capabilities")
};

pub static CHRONO_SHOT_DATA: TableDef = TableDef {
    groups: ["Garmin", "ChronoShotData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ShotSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(1, "ShotNum", &[]),
    ],
    ..TableDef::new("Garmin::ChronoShotData")
};

pub static PROJECTILE_TYPE: Names = &[
    (0, "Arrow"),
    (1, "Rifle Cartridge"),
    (2, "Pistol Cartridge"),
    (3, "Shotshell"),
    (4, "Air Rifle Pellet"),
    (5, "Other"),
];

pub static CHRONO_SHOT_SESSION: TableDef = TableDef {
    groups: ["Garmin", "ChronoShotSession", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "MinSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(1, "MaxSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(2, "AvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(3, "ShotCount", &[]),
        tag(4, "ProjectileType", &[PrintMap(PROJECTILE_TYPE)]),
        tag(5, "GrainWeight", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " gr"])]),
        tag(6, "StandardDeviation", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
    ],
    ..TableDef::new("Garmin::ChronoShotSession")
};

pub static CLIMB_PRO_EVENT: Names = &[(0, "Approach"), (1, "Start"), (2, "Complete")];

pub static CLIMB_PRO: TableDef = TableDef {
    groups: ["Garmin", "ClimbPro", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(1, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(2, "ClimbProEvent", &[PrintMap(CLIMB_PRO_EVENT)]),
        tag(3, "ClimbNumber", &[]),
        tag(4, "ClimbCategory", &[]),
        tag(5, "CurrentDist", &[PrintConv(|v, _| cat![v, " m"])]),
    ],
    ..TableDef::new("Garmin::ClimbPro")
};

pub static CLUBS: TableDef = TableDef {
    groups: ["Garmin", "Clubs", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(6, "AverageDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(19, "MaxDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
    ],
    ..TableDef::new("Garmin::Clubs")
};

pub static COMMON: TableDef = TableDef {
    groups: ["Garmin", "File", "Unknown"],
    tag_prefix: Some(""),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(250, "PartIndex", &[]),
        tag(253, "TimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(254, "MessageIndex", &[]),
    ],
    ..TableDef::new("Garmin::Common")
};

pub static CONNECT_IQ_FIELD: TableDef = TableDef {
    groups: ["Garmin", "ConnectIQField", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(1, "AppID", &[]), tag(2, "DataField", &[]), tag(100, "ScreenID", &[]), tag(101, "FieldBits", &[])],
    ..TableDef::new("Garmin::ConnectIQField")
};

pub static CONNECTIVITY: TableDef = TableDef {
    groups: ["Garmin", "Connectivity", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "BluetoothEnabled", &[]),
        tag(1, "BluetoothLeEnabled", &[]),
        tag(2, "AntEnabled", &[]),
        tag(3, "ConnectivityName", &[]),
        tag(4, "LiveTrackingEnabled", &[]),
        tag(5, "WeatherConditionsEnabled", &[]),
        tag(6, "WeatherAlertsEnabled", &[]),
        tag(7, "AutoActivityUploadEnabled", &[]),
        tag(8, "CourseDownloadEnabled", &[]),
        tag(9, "WorkoutDownloadEnabled", &[]),
        tag(10, "GPSEphemerisDownloadEnabled", &[]),
        tag(11, "IncidentDetectionEnabled", &[]),
        tag(12, "GrouptrackEnabled", &[]),
    ],
    ..TableDef::new("Garmin::Connectivity")
};

pub static COURSE_CAPABILITIES: Names = &[
    (0, "Processed"),
    (1, "Valid"),
    (2, "time"),
    (3, "Distance"),
    (4, "Position"),
    (5, "Heart Rate"),
    (6, "Power"),
    (7, "Cadence"),
    (8, "Training"),
    (9, "Navigation"),
    (10, "Bikeway"),
    (12, "Aviation"),
];

pub static COURSE: TableDef = TableDef {
    groups: ["Garmin", "Course", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(4, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(5, "CourseName", &[]),
        tag(6, "Capabilities", &[PrintBits(COURSE_CAPABILITIES)]),
        tag(7, "SubSport", &[PrintMap(SUB_SPORT)]),
    ],
    ..TableDef::new("Garmin::Course")
};

pub static COURSE_POINT_ENUM: Names = &[
    (0, "Generic"),
    (1, "Summit"),
    (2, "Valley"),
    (3, "Water"),
    (4, "Food"),
    (5, "Danger"),
    (6, "Left"),
    (7, "Right"),
    (8, "Straight"),
    (9, "First Aid"),
    (10, "Fourth Category"),
    (11, "Third Category"),
    (12, "Second Category"),
    (13, "First Category"),
    (14, "Hors Category"),
    (15, "Sprint"),
    (16, "Left Fork"),
    (17, "Right Fork"),
    (18, "Middle Fork"),
    (19, "Slight Left"),
    (20, "Sharp Left"),
    (21, "Slight Right"),
    (22, "Sharp Right"),
    (23, "U Turn"),
    (24, "Segment Start"),
    (25, "Segment End"),
    (27, "Campsite"),
    (28, "Aid Station"),
    (29, "Rest Area"),
    (30, "General Distance"),
    (31, "Service"),
    (32, "Energy Gel"),
    (33, "Sports Drink"),
    (34, "Mile Marker"),
    (35, "Checkpoint"),
    (36, "Shelter"),
    (37, "Meeting Spot"),
    (38, "Overlook"),
    (39, "Toilet"),
    (40, "Shower"),
    (41, "Gear"),
    (42, "Sharp Curve"),
    (43, "Steep Incline"),
    (44, "Tunnel"),
    (45, "Bridge"),
    (46, "Obstacle"),
    (47, "Crossing"),
    (48, "Store"),
    (49, "Transition"),
    (50, "Navaid"),
    (51, "Transport"),
    (52, "Alert"),
    (53, "Info"),
];

pub static COURSE_POINT: TableDef = TableDef {
    groups: ["Garmin", "CoursePoint", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "GPSDateTime", &[
            Group2("Time"),
            IsTimeStamp,
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(2, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(3, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(4, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(5, "CoursePointType", &[PrintMap(COURSE_POINT_ENUM)]),
        tag(6, "CoursePointName", &[]),
        tag(8, "Favorite", &[]),
        tag(13, "Cutoff", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(14, "Notes", &[]),
        tag(15, "Rest", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
    ],
    ..TableDef::new("Garmin::CoursePoint")
};

pub static DATA_FIELDS: Names = &[
    (0, "Total Calories"),
    (3, "Cadence"),
    (4, "Avg Cadence"),
    (5, "Lap Cadence"),
    (6, "Distance"),
    (7, "Lap Distance"),
    (9, "Altitude"),
    (11, "Grade"),
    (12, "Heading"),
    (13, "Heart Rate"),
    (14, "Avg HR"),
    (15, "Lap HR"),
    (16, "HR Max"),
    (17, "Avg HR Max"),
    (18, "Lap HR Max"),
    (19, "HRr"),
    (20, "Avg HRr"),
    (21, "Lap HRr"),
    (22, "HR Zone"),
    (23, "HR Gauge"),
    (24, "laps"),
    (28, "Ete"),
    (29, "Distance To Next"),
    (30, "Time To Next"),
    (31, "Dest Wpt"),
    (32, "Next Wpt"),
    (33, "Pace"),
    (34, "Avg Pace"),
    (35, "Lap Pace"),
    (36, "Power"),
    (37, "Avg Power"),
    (39, "Lap Power"),
    (40, "Max Power"),
    (43, "Power Zone"),
    (45, "Steps"),
    (48, "Speed"),
    (49, "Avg Speed"),
    (50, "Lap Speed"),
    (53, "Sunrise"),
    (54, "Sunset"),
    (55, "Elapsed Time"),
    (56, "Timer"),
    (57, "Avg Lap Time"),
    (58, "Lap Time"),
    (59, "Time Of Day"),
    (60, "Total Ascent"),
    (61, "Total Descent"),
    (63, "Time Ahead"),
    (67, "Repetition"),
    (77, "Vert Spd"),
    (78, "Temperature"),
    (80, "30 S Power"),
    (84, "Last Lap Distance"),
    (85, "Last Lap Pace"),
    (86, "Last Lap Speed"),
    (87, "Last Lap Time"),
    (91, "Maximum Speed"),
    (92, "Bearing"),
    (93, "Eta"),
    (94, "Eta At Next"),
    (96, "Battery Pct"),
    (97, "GPS"),
    (99, "Aerobic Te"),
    (100, "Last Lap Power"),
    (108, "Last Lap Cadence"),
    (165, "Last Lap HR"),
    (170, "Vertical Oscillation"),
    (171, "Avg Vert Osc"),
    (172, "Lap Vert Osc"),
    (173, "Ground Contact Time"),
    (174, "Avg Gct"),
    (175, "Lap Gct"),
    (187, "Last Lap HR Max"),
    (188, "Last Lap HRr"),
    (197, "Dist Remaining"),
    (199, "Time In HR Zone 1"),
    (200, "Time In HR Zone 2"),
    (201, "Time In HR Zone 3"),
    (202, "Time In HR Zone 4"),
    (203, "Time In HR Zone 5"),
    (214, "24 Hour Max"),
    (215, "24 Hour Min"),
    (216, "Connect IQ Field"),
    (219, "Avg Ascent"),
    (220, "Avg Descent"),
    (221, "Max Ascent"),
    (222, "Max Descent"),
    (223, "Lap Ascent"),
    (224, "Lap Descent"),
    (225, "Last Lap Ascent"),
    (226, "Last Lap Descent"),
    (227, "Min Altitude"),
    (228, "Max Altitude"),
    (229, "GPS Altitude"),
    (230, "Vert Dist To Dest"),
    (231, "Ambient Press"),
    (233, "Glide Ratio"),
    (234, "Glide Ratio Dest"),
    (235, "Vert Speed To Tgt"),
    (236, "Course"),
    (237, "GPS Heading"),
    (238, "Compass Hdg"),
    (239, "Off Course"),
    (240, "Location"),
    (241, "Dest Location"),
    (242, "Lat Lon"),
    (243, "Vel Made Good"),
    (245, "Active Calories"),
    (246, "Next Fork"),
    (302, "Step Distance"),
    (303, "Step Time"),
    (304, "Step Speed"),
    (305, "Step Pace"),
    (307, "Gct Balance"),
    (308, "Avg Gct Bal"),
    (309, "Lap Gct Bal"),
    (310, "Vertical Ratio"),
    (311, "Avg Vert Ratio"),
    (312, "Lap Vert Ratio"),
    (313, "Stride Length"),
    (314, "Avg Stride Len"),
    (315, "Lap Stride Len"),
    (320, "Perform Cond"),
    (395, "Battery Hours"),
    (423, "Muscle O2 Sat"),
    (424, "Total Hemaglobin"),
    (433, "Anaerobic Te"),
    (452, "Resp Rate"),
    (455, "Total Time"),
    (462, "Est Total Dist"),
    (478, "Load"),
    (511, "Workout Comparison"),
    (512, "Cadence Gauge"),
    (520, "Primary Target"),
    (522, "Duration"),
    (524, "Vert Osc Gauge"),
    (525, "Vert Ratio Gauge"),
    (526, "Ground Contact Time Gauge"),
    (527, "Gct Balance Gauge"),
    (528, "Power Gauge"),
    (529, "Compass Gauge"),
    (530, "Te Gauge"),
    (531, "Asc Des Gauge"),
    (532, "Overall Ahead Behind"),
    (578, "Secondary Target"),
    (580, "Stamina Potential"),
    (581, "Stamina"),
    (582, "Distance Remaining"),
    (583, "Time Remaining"),
    (585, "Gauge Dist"),
    (586, "Altitude Chart"),
    (587, "Barometer Chart"),
    (588, "Heart Rate Chart"),
    (589, "Pace Chart"),
    (590, "Speed Chart"),
    (591, "Power Chart"),
    (597, "Gauge Time"),
    (610, "HR Zones Ratio"),
    (616, "Time Of Day Seconds"),
    (656, "Grade Adjusted Pace"),
];

pub static SCREEN_TYPE: Names = &[
    (21, "Clock"),
    (22, "HR Gauge"),
    (25, "Map"),
    (26, "Virtual Partner"),
    (27, "Run Dynamics"),
    (30, "Music"),
    (32, "Custom Lap Banner"),
    (35, "Compass"),
    (38, "Workout"),
    (44, "Altitude"),
    (56, "Segment"),
    (57, "Group Track List"),
    (74, "Lap Summary"),
    (104, "Climb Pro"),
    (109, "Track Laps"),
    (122, "Track Summary"),
    (127, "Stamina"),
    (162, "Group Ride"),
];

/// None of the messages below appear in the offical Garmin documentation (they were obtained from.
pub static DATA_SCREEN: TableDef = TableDef {
    groups: ["Garmin", "DataScreen", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(3, "NrFields", &[]),
        tag(7, "DataFields", &[PrintMap(DATA_FIELDS)]),
        tag(8, "Layout", &[]),
        tag(9, "Position", &[]),
        tag(10, "ScreenType", &[PrintMap(SCREEN_TYPE)]),
    ],
    ..TableDef::new("Garmin::DataScreen")
};

/// Developer data tags (filled in at runtime)
pub static DEV: TableDef = TableDef {
    groups: ["Garmin", "Developer", "Unknown"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[],
    ..TableDef::new("Garmin::Dev")
};

pub static MANUFACTURER: Names = &[
    (1, "Garmin"),
    (2, "Garmin FR405 ANTFS"),
    (3, "Zephyr"),
    (4, "Dayton"),
    (5, "IDT"),
    (6, "SRM"),
    (7, "Quarq"),
    (8, "Ibike"),
    (9, "Saris"),
    (10, "Spark Hk"),
    (11, "Tanita"),
    (12, "Echowell"),
    (13, "Dynastream Oem"),
    (14, "Nautilus"),
    (15, "Dynastream"),
    (16, "Timex"),
    (17, "Metrigear"),
    (18, "Xelic"),
    (19, "Beurer"),
    (20, "Cardiosport"),
    (21, "A And D"),
    (22, "Hmm"),
    (23, "Suunto"),
    (24, "Thita Elektronik"),
    (25, "Gpulse"),
    (26, "Clean Mobile"),
    (27, "Pedal Brain"),
    (28, "Peaksware"),
    (29, "Saxonar"),
    (30, "Lemond Fitness"),
    (31, "Dexcom"),
    (32, "Wahoo Fitness"),
    (33, "Octane Fitness"),
    (34, "Archinoetics"),
    (35, "The Hurt Box"),
    (36, "Citizen Systems"),
    (37, "Magellan"),
    (38, "Osynce"),
    (39, "Holux"),
    (40, "Concept2"),
    (41, "Shimano"),
    (42, "One Giant Leap"),
    (43, "Ace Sensor"),
    (44, "Brim Brothers"),
    (45, "Xplova"),
    (46, "Perception Digital"),
    (47, "Bf1systems"),
    (48, "Pioneer"),
    (49, "Spantec"),
    (50, "Metalogics"),
    (51, "4iiiis"),
    (52, "Seiko Epson"),
    (53, "Seiko Epson Oem"),
    (54, "Ifor Powell"),
    (55, "Maxwell Guider"),
    (56, "Star Trac"),
    (57, "Breakaway"),
    (58, "Alatech Technology Ltd"),
    (59, "Mio Technology Europe"),
    (60, "Rotor"),
    (61, "Geonaute"),
    (62, "ID Bike"),
    (63, "Specialized"),
    (64, "Wtek"),
    (65, "Physical Enterprises"),
    (66, "North Pole Engineering"),
    (67, "Bkool"),
    (68, "Cateye"),
    (69, "Stages Cycling"),
    (70, "Sigmasport"),
    (71, "Tomtom"),
    (72, "Peripedal"),
    (73, "Wattbike"),
    (76, "Moxy"),
    (77, "Ciclosport"),
    (78, "Powerbahn"),
    (79, "Acorn Projects Aps"),
    (80, "Lifebeam"),
    (81, "Bontrager"),
    (82, "Wellgo"),
    (83, "Scosche"),
    (84, "Magura"),
    (85, "Woodway"),
    (86, "Elite"),
    (87, "Nielsen Kellerman"),
    (88, "Dk City"),
    (89, "Tacx"),
    (90, "Direction Technology"),
    (91, "Magtonic"),
    (92, "1partcarbon"),
    (93, "Inside Ride Technologies"),
    (94, "Sound Of Motion"),
    (95, "Stryd"),
    (96, "ICG"),
    (97, "MiPulse"),
    (98, "BSX Athletics"),
    (99, "Look"),
    (100, "Campagnolo Srl"),
    (101, "Body Bike Smart"),
    (102, "Praxisworks"),
    (103, "Limits Technology"),
    (104, "Topaction Technology"),
    (105, "Cosinuss"),
    (106, "Fitcare"),
    (107, "Magene"),
    (108, "Giant Manufacturing Co"),
    (109, "Tigrasport"),
    (110, "Salutron"),
    (111, "Technogym"),
    (112, "Bryton Sensors"),
    (113, "Latitude Limited"),
    (114, "Soaring Technology"),
    (115, "iGPSPORT"),
    (116, "Thinkrider"),
    (117, "Gopher Sport"),
    (118, "Waterrower"),
    (119, "Orangetheory"),
    (120, "Inpeak"),
    (121, "Kinetic"),
    (122, "Johnson Health Tech"),
    (123, "Polar Electro"),
    (124, "Seesense"),
    (125, "Nci Technology"),
    (126, "IQsquare"),
    (127, "Leomo"),
    (128, "Ifit Com"),
    (129, "Coros Byte"),
    (130, "Versa Design"),
    (131, "Chileaf"),
    (132, "Cycplus"),
    (133, "Gravaa Byte"),
    (134, "Sigeyi"),
    (135, "Coospo"),
    (136, "Geoid"),
    (137, "Bosch"),
    (138, "Kyto"),
    (139, "Kinetic Sports"),
    (140, "Decathlon Byte"),
    (141, "Tq Systems"),
    (142, "Tag Heuer"),
    (143, "Keiser Fitness"),
    (144, "Zwift Byte"),
    (145, "Porsche EP"),
    (146, "Blackbird"),
    (147, "Meilan Byte"),
    (148, "Ezon"),
    (149, "Laisi"),
    (150, "Myzone"),
    (151, "Abawo"),
    (152, "Bafang"),
    (153, "Luhong Technology"),
    (255, "Development"),
    (257, "Healthandlife"),
    (258, "Lezyne"),
    (259, "Scribe Labs"),
    (260, "Zwift"),
    (261, "Watteam"),
    (262, "Recon"),
    (263, "Favero Electronics"),
    (264, "Dynovelo"),
    (265, "Strava"),
    (266, "Precor"),
    (267, "Bryton"),
    (268, "Sram"),
    (269, "Navman"),
    (270, "Cobi"),
    (271, "Spivi"),
    (272, "Mio Magellan"),
    (273, "Evesports"),
    (274, "Sensitivus Gauge"),
    (275, "Podoon"),
    (276, "Life Time Fitness"),
    (277, "Falco E Motors"),
    (278, "Minoura"),
    (279, "Cycliq"),
    (280, "Luxottica"),
    (281, "Trainer Road"),
    (282, "The Sufferfest"),
    (283, "Fullspeedahead"),
    (284, "Virtualtraining"),
    (285, "Feedbacksports"),
    (286, "Omata"),
    (287, "VDO"),
    (288, "Magneticdays"),
    (289, "Hammerhead"),
    (290, "Kinetic By Kurt"),
    (291, "Shapelog"),
    (292, "Dabuziduo"),
    (293, "Jetblack"),
    (294, "Coros"),
    (295, "Virtugo"),
    (296, "Velosense"),
    (297, "Cycligentinc"),
    (298, "Trailforks"),
    (299, "Mahle Ebikemotion"),
    (300, "Nurvv"),
    (301, "Microprogram"),
    (302, "Zone5cloud"),
    (303, "Greenteg"),
    (304, "Yamaha Motors"),
    (305, "Whoop"),
    (306, "Gravaa"),
    (307, "Onelap"),
    (308, "Monark Exercise"),
    (309, "Form"),
    (310, "Decathlon"),
    (311, "Syncros"),
    (312, "Heatup"),
    (313, "Cannondale"),
    (314, "True Fitness"),
    (315, "RGT Cycling"),
    (316, "Vasa"),
    (317, "Race Republic"),
    (318, "Fazua"),
    (319, "Oreka Training"),
    (320, "LSEC"),
    (321, "Lululemon Studio"),
    (322, "Shanyue"),
    (323, "Spinning MDA"),
    (324, "Hilldating"),
    (325, "Aero Sensor"),
    (326, "Nike"),
    (327, "Magicshine"),
    (328, "Ictrainer"),
    (329, "Absolute Cycling"),
    (330, "Eo Swimbetter"),
    (331, "Mywhoosh"),
    (332, "Ravemen"),
    (333, "Tektro Racing Products"),
    (334, "Darad Innovation Corporation"),
    (335, "Cycloptim"),
    (337, "Runna"),
    (339, "Zepp"),
    (340, "Peloton"),
    (341, "Carv"),
    (342, "Tissot"),
    (345, "Real Velo"),
    (346, "Wetech"),
    (347, "Jespr"),
    (348, "Huawei"),
    (349, "Gotoes"),
    (5759, "ActiGraph Corp"),
];

pub static DEVELOPER_DATA_ID: TableDef = TableDef {
    groups: ["Garmin", "DevDataID", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "DeveloperID", &[]),
        tag(1, "ApplicationID", &[]),
        tag(2, "ManufacturerID", &[PrintMap(MANUFACTURER)]),
        tag(3, "DeveloperDataIndex", &[]),
        tag(4, "ApplicationVersion", &[]),
    ],
    ..TableDef::new("Garmin::DeveloperDataID")
};

pub static BATTERY_STATUS: Names = &[
    (1, "New"),
    (2, "Good"),
    (3, "Ok"),
    (4, "Low"),
    (5, "Critical"),
    (6, "Charging"),
    (7, "Unknown"),
];

pub static DEVICE_AUX_BATTERY_INFO: TableDef = TableDef {
    groups: ["Garmin", "AuxBattery", "Device"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "DeviceIndex", &[]),
        tag(1, "BatteryVoltage", &[ValueConv(|v, _| v / 256), PrintConv(|v, _| cat![v, " V"])]),
        tag(2, "BatteryStatus", &[PrintMap(BATTERY_STATUS)]),
        tag(3, "BatteryIdentifier", &[]),
    ],
    ..TableDef::new("Garmin::DeviceAuxBatteryInfo")
};

pub static BODY_LOCATION: Names = &[
    (0, "Left Leg"),
    (1, "Left Calf"),
    (2, "Left Shin"),
    (3, "Left Hamstring"),
    (4, "Left Quad"),
    (5, "Left Glute"),
    (6, "Right Leg"),
    (7, "Right Calf"),
    (8, "Right Shin"),
    (9, "Right Hamstring"),
    (10, "Right Quad"),
    (11, "Right Glute"),
    (12, "Torso Back"),
    (13, "Left Lower Back"),
    (14, "Left Upper Back"),
    (15, "Right Lower Back"),
    (16, "Right Upper Back"),
    (17, "Torso Front"),
    (18, "Left Abdomen"),
    (19, "Left Chest"),
    (20, "Right Abdomen"),
    (21, "Right Chest"),
    (22, "Left Arm"),
    (23, "Left Shoulder"),
    (24, "Left Bicep"),
    (25, "Left Tricep"),
    (26, "Left Brachioradialis"),
    (27, "Left Forearm Extensors"),
    (28, "Right Arm"),
    (29, "Right Shoulder"),
    (30, "Right Bicep"),
    (31, "Right Tricep"),
    (32, "Right Brachioradialis"),
    (33, "Right Forearm Extensors"),
    (34, "Neck"),
    (35, "Throat"),
    (36, "Waist Mid Back"),
    (37, "Waist Front"),
    (38, "Waist Left"),
    (39, "Waist Right"),
];

pub static ANT_NETWORK: Names = &[(0, "Public"), (1, "Antplus"), (2, "Antfs"), (3, "Private")];

pub static SOURCE_TYPE: Names = &[
    (0, "Ant"),
    (1, "Antplus"),
    (2, "Bluetooth"),
    (3, "Bluetooth Low Energy"),
    (4, "Wifi"),
    (5, "Local"),
];

pub static DEVICE_INFO: TableDef = TableDef {
    groups: ["Garmin", "DeviceInfo", "Device"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "DeviceIndex", &[]),
        tag(1, "DeviceType", &[]),
        tag(2, "Manufacturer", &[PrintMap(MANUFACTURER)]),
        tag(3, "SerialNumber", &[]),
        tag(4, "Product", &[]),
        tag(5, "SoftwareVersion", &[ValueConv(|v, _| v / 100)]),
        tag(6, "HardwareVersion", &[]),
        tag(7, "CumOperatingTime", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(10, "BatteryVoltage", &[ValueConv(|v, _| v / 256), PrintConv(|v, _| cat![v, " V"])]),
        tag(11, "BatteryStatus", &[PrintMap(BATTERY_STATUS)]),
        tag(18, "SensorPosition", &[PrintMap(BODY_LOCATION)]),
        tag(19, "Descriptor", &[]),
        tag(20, "AntTransmissionType", &[]),
        tag(21, "AntDeviceNumber", &[]),
        tag(22, "AntNetwork", &[PrintMap(ANT_NETWORK)]),
        tag(24, "AntID", &[]),
        tag(25, "SourceType", &[PrintMap(SOURCE_TYPE)]),
        tag(27, "ProductName", &[]),
        tag(32, "BatteryLevel", &[PrintConv(|v, _| cat![v, " %"])]),
    ],
    ..TableDef::new("Garmin::DeviceInfo")
};

pub static BACKLIGHT_MODE: Names = &[
    (0, "Off"),
    (1, "Manual"),
    (2, "Key And Messages"),
    (3, "Auto Brightness"),
    (4, "Smart Notifications"),
    (5, "Key And Messages Night"),
    (6, "Key And Messages And Smart Notifications"),
];

pub static DATE_MODE: Names = &[(0, "Day Month"), (1, "Month Day")];

pub static DISPLAY_ORIENTATION: Names = &[
    (0, "Auto"),
    (1, "Portrait"),
    (2, "Landscape"),
    (3, "Portrait Flipped"),
    (4, "Landscape Flipped"),
];

pub static SIDE: Names = &[(0, "Right"), (1, "Left")];

pub static AUTO_SYNC_FREQUENCY: Names = &[
    (0, "Never"),
    (1, "Occasionally"),
    (2, "Frequent"),
    (3, "Once A Day"),
    (4, "Remote"),
];

pub static TAP_SENSITIVITY: Names = &[(0, "High"), (1, "Medium"), (2, "Low")];

pub static DEVICE_SETTINGS: TableDef = TableDef {
    groups: ["Garmin", "DeviceSettings", "Device"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ActiveTimeZone", &[]),
        tag(1, "UtcOffset", &[]),
        tag(2, "TimeOffset", &[]),
        tag(4, "TimeMode", &[]),
        tag(5, "TimeZoneOffset", &[]),
        tag(8, "AlarmsTime", &[]),
        tag(12, "BacklightMode", &[PrintMap(BACKLIGHT_MODE)]),
        tag(28, "AlarmsEnabled", &[]),
        tag(36, "ActivityTrackerEnabled", &[]),
        tag(39, "ClockTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(40, "PagesEnabled", &[]),
        tag(46, "MoveAlertEnabled", &[]),
        tag(47, "DateMode", &[PrintMap(DATE_MODE)]),
        tag(55, "DisplayOrientation", &[PrintMap(DISPLAY_ORIENTATION)]),
        tag(56, "MountingSide", &[PrintMap(SIDE)]),
        tag(57, "DefaultPage", &[]),
        tag(58, "AutosyncMinSteps", &[PrintConv(|v, _| cat![v, " steps"])]),
        tag(59, "AutosyncMinTime", &[PrintConv(|v, _| cat![v, " minutes"])]),
        tag(80, "LactateThresholdAutodetectEnabled", &[]),
        tag(86, "BleAutoUploadEnabled", &[]),
        tag(89, "AutoSyncFrequency", &[PrintMap(AUTO_SYNC_FREQUENCY)]),
        tag(90, "AutoActivityDetect", &[]),
        tag(92, "AlarmsRepeat", &[]),
        tag(94, "NumberOfScreens", &[]),
        tag(95, "SmartNotificationDisplayOrientation", &[PrintMap(DISPLAY_ORIENTATION)]),
        tag(134, "TapInterface", &[PrintMap(SWITCH)]),
        tag(174, "TapSensitivity", &[PrintMap(TAP_SENSITIVITY)]),
    ],
    ..TableDef::new("Garmin::DeviceSettings")
};

pub static DEVICE_STATUS: TableDef = TableDef {
    groups: ["Garmin", "DeviceStatus", "Device"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "BatteryVoltage", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " V"])]),
        tag(2, "BatteryLevel", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(3, "Temperature", &[PrintConv(|v, _| cat![v, " C"])]),
    ],
    ..TableDef::new("Garmin::DeviceStatus")
};

pub static DEVICE_USED: TableDef = TableDef {
    groups: ["Garmin", "DeviceUsed", "Device"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "DevSpeed", &[]),
        tag(1, "DevDistance", &[]),
        tag(2, "DevCadence", &[]),
        tag(3, "DevElevation", &[]),
        tag(4, "DevHeartRate", &[]),
        tag(6, "DevPower", &[]),
    ],
    ..TableDef::new("Garmin::DeviceUsed")
};

pub static DIVE_ALARM_TYPE: Names = &[(0, "Depth"), (1, "time"), (2, "Speed")];

pub static TONE: Names = &[(0, "Off"), (1, "Tone"), (2, "Vibrate"), (3, "Tone And Vibrate")];

pub static DIVE_ALARM: TableDef = TableDef {
    groups: ["Garmin", "DiveAlarm", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Depth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(1, "Time", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(2, "Enabled", &[]),
        tag(3, "AlarmType", &[PrintMap(DIVE_ALARM_TYPE)]),
        tag(4, "Sound", &[PrintMap(TONE)]),
        tag(5, "DiveTypes", &[]),
        tag(6, "ID", &[]),
        tag(7, "PopupEnabled", &[]),
        tag(8, "TriggerOnDescent", &[]),
        tag(9, "TriggerOnAscent", &[]),
        tag(10, "Repeating", &[]),
        tag(11, "Speed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " mps"])]),
    ],
    ..TableDef::new("Garmin::DiveAlarm")
};

pub static DIVE_APNEA_ALARM: TableDef = TableDef {
    groups: ["Garmin", "DiveApneaAlarm", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Depth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(1, "Time", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(2, "Enabled", &[]),
        tag(3, "AlarmType", &[PrintMap(DIVE_ALARM_TYPE)]),
        tag(4, "Sound", &[PrintMap(TONE)]),
        tag(5, "DiveTypes", &[]),
        tag(6, "ID", &[]),
        tag(7, "PopupEnabled", &[]),
        tag(8, "TriggerOnDescent", &[]),
        tag(9, "TriggerOnAscent", &[]),
        tag(10, "Repeating", &[]),
        tag(11, "Speed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " mps"])]),
    ],
    ..TableDef::new("Garmin::DiveApneaAlarm")
};

pub static DIVE_GAS_STATUS: Names = &[(0, "Disabled"), (1, "Enabled"), (2, "Backup Only")];

pub static DIVE_GAS_MODE: Names = &[(0, "Open Circuit"), (1, "Closed Circuit Diluent")];

pub static DIVE_GAS: TableDef = TableDef {
    groups: ["Garmin", "DiveGas", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "HeliumContent", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(1, "OxygenContent", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(2, "Status", &[PrintMap(DIVE_GAS_STATUS)]),
        tag(3, "Mode", &[PrintMap(DIVE_GAS_MODE)]),
    ],
    ..TableDef::new("Garmin::DiveGas")
};

pub static TISSUE_MODEL_TYPE: Names = &[(0, "Zhl 16c")];

pub static WATER_TYPE: Names = &[(0, "Fresh"), (1, "Salt"), (2, "En13319"), (3, "Custom")];

pub static DIVE_BACKLIGHT_MODE: Names = &[(0, "At Depth"), (1, "Always On")];

pub static BACKLIGHT_TIMEOUT: Names = &[(0, "Infinite")];

pub static CCR_SETPOINT_SWITCH_MODE: Names = &[(0, "Manual"), (1, "Automatic")];

pub static GAS_CONSUMPTION_RATE_TYPE: Names = &[(0, "Pressure Sac"), (1, "Volume Sac"), (2, "Rmv")];

pub static NO_FLY_TIME_MODE: Names = &[(0, "Standard"), (1, "Flat 24 Hours")];

pub static DIVE_SETTINGS: TableDef = TableDef {
    groups: ["Garmin", "DiveSettings", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "DiveSettingsName", &[]),
        tag(1, "Model", &[PrintMap(TISSUE_MODEL_TYPE)]),
        tag(2, "GfLow", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(3, "GfHigh", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(4, "WaterType", &[PrintMap(WATER_TYPE)]),
        tag(5, "WaterDensity", &[PrintConv(|v, _| cat![v, " kg/m^3"])]),
        tag(6, "PO2Warn", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(7, "PO2Critical", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(8, "PO2Deco", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(9, "SafetyStopEnabled", &[]),
        tag(10, "BottomDepth", &[]),
        tag(11, "BottomTime", &[]),
        tag(12, "ApneaCountdownEnabled", &[]),
        tag(13, "ApneaCountdownTime", &[]),
        tag(14, "BacklightMode", &[PrintMap(DIVE_BACKLIGHT_MODE)]),
        tag(15, "BacklightBrightness", &[]),
        tag(16, "BacklightTimeout", &[PrintMap(BACKLIGHT_TIMEOUT)]),
        tag(17, "RepeatDiveInterval", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(18, "SafetyStopTime", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(19, "HeartRateSourceType", &[PrintMap(SOURCE_TYPE)]),
        tag(20, "HeartRateSource", &[]),
        tag(21, "TravelGas", &[]),
        tag(22, "CCRLowSetpointSwitchMode", &[PrintMap(CCR_SETPOINT_SWITCH_MODE)]),
        tag(23, "CCRLowSetpoint", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(24, "CCRLowSetpointDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(25, "CCRHighSetpointSwitchMode", &[PrintMap(CCR_SETPOINT_SWITCH_MODE)]),
        tag(26, "CCRHighSetpoint", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(27, "CCRHighSetpointDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(29, "GasConsumptionDisplay", &[PrintMap(GAS_CONSUMPTION_RATE_TYPE)]),
        tag(30, "UpKeyEnabled", &[]),
        tag(35, "DiveSounds", &[PrintMap(TONE)]),
        tag(36, "LastStopMultiple", &[ValueConv(|v, _| v / 10)]),
        tag(37, "NoFlyTimeMode", &[PrintMap(NO_FLY_TIME_MODE)]),
    ],
    ..TableDef::new("Garmin::DiveSettings")
};

pub static MESG_NUM: Names = &[
    (0, "FileID"),
    (1, "Capabilities"),
    (2, "DeviceSettings"),
    (3, "UserProfile"),
    (4, "HRMProfile"),
    (5, "SDMProfile"),
    (6, "BikeProfile"),
    (7, "ZonesTarget"),
    (8, "HRZone"),
    (9, "PowerZone"),
    (10, "MetZone"),
    (12, "Sport"),
    (13, "TrainingSettings"),
    (14, "DataScreen"),
    (15, "Goal"),
    (16, "Alert"),
    (17, "RangeAlert"),
    (18, "Session"),
    (19, "Lap"),
    (20, "Record"),
    (21, "Event"),
    (22, "DeviceUsed"),
    (23, "DeviceInfo"),
    (26, "Workout"),
    (27, "WorkoutStep"),
    (28, "Schedule"),
    (29, "Location"),
    (30, "WeightScale"),
    (31, "Course"),
    (32, "CoursePoint"),
    (33, "Totals"),
    (34, "Activity"),
    (35, "Software"),
    (37, "FileCapabilities"),
    (38, "MesgCapabilities"),
    (39, "FieldCapabilities"),
    (49, "FileCreator"),
    (51, "BloodPressure"),
    (53, "SpeedZone"),
    (55, "Monitoring"),
    (70, "MapLayer"),
    (71, "Routing"),
    (72, "TrainingFile"),
    (78, "HRV"),
    (79, "UserMetrics"),
    (80, "AntRx"),
    (81, "AntTx"),
    (82, "AntChannelID"),
    (89, "OpenWaterEvent"),
    (101, "Length"),
    (103, "MonitoringInfo"),
    (104, "DeviceStatus"),
    (105, "Pad"),
    (106, "SlaveDevice"),
    (113, "BestEffort"),
    (114, "PersonalRecord"),
    (127, "Connectivity"),
    (128, "WeatherConditions"),
    (129, "WeatherAlert"),
    (131, "CadenceZone"),
    (132, "HR"),
    (140, "ActivityMetrics"),
    (141, "EPOStatus"),
    (142, "SegmentLap"),
    (143, "MultisportSettings"),
    (144, "MultisportActivity"),
    (145, "MemoGlob"),
    (147, "SensorSettings"),
    (148, "SegmentID"),
    (149, "SegmentLeaderboardEntry"),
    (150, "SegmentPoint"),
    (151, "SegmentFile"),
    (152, "Metronome"),
    (158, "WorkoutSession"),
    (159, "WatchfaceSettings"),
    (160, "GPSMetadata"),
    (161, "CameraEvent"),
    (162, "TimeStampCorrelation"),
    (164, "GyroscopeData"),
    (165, "AccelerometerData"),
    (167, "ThreeDSensorCalibration"),
    (169, "VideoFrame"),
    (170, "ConnectIQField"),
    (173, "Clubs"),
    (174, "OBDIIData"),
    (177, "NMEASentence"),
    (178, "AviationAttitude"),
    (184, "Video"),
    (185, "VideoTitle"),
    (186, "VideoDescription"),
    (187, "VideoClip"),
    (188, "OHRSettings"),
    (189, "WaypointHandling"),
    (190, "GolfCourse"),
    (191, "GolfStats"),
    (192, "Score"),
    (193, "Hole"),
    (194, "Shot"),
    (200, "ExdScreenConfiguration"),
    (201, "ExdDataFieldConfiguration"),
    (202, "ExdDataConceptConfiguration"),
    (206, "FieldDescription"),
    (207, "DeveloperDataID"),
    (208, "MagnetometerData"),
    (209, "BarometerData"),
    (210, "OneDSensorCalibration"),
    (211, "MonitoringHRData"),
    (216, "TimeInZone"),
    (222, "AlarmSettings"),
    (225, "Set"),
    (227, "StressLevel"),
    (229, "MaxMetData"),
    (243, "MusicInfo"),
    (258, "DiveSettings"),
    (259, "DiveGas"),
    (262, "DiveAlarm"),
    (264, "ExerciseTitle"),
    (268, "DiveSummary"),
    (269, "SPO2Data"),
    (273, "SleepDataInfo"),
    (275, "SleepLevel"),
    (285, "Jump"),
    (289, "AADAccelFeatures"),
    (290, "BeatIntervals"),
    (297, "RespirationRate"),
    (302, "HSAAccelerometerData"),
    (304, "HSAStepData"),
    (305, "HSA_SPO2Data"),
    (306, "HSAStressData"),
    (307, "HSARespirationData"),
    (308, "HSAHeartRateData"),
    (309, "MtbCx"),
    (310, "Race"),
    (311, "SplitTime"),
    (312, "Split"),
    (313, "SplitSummary"),
    (314, "HSABodyBatteryData"),
    (315, "HSAEvent"),
    (317, "ClimbPro"),
    (319, "TankUpdate"),
    (321, "PowerMode"),
    (323, "TankSummary"),
    (326, "GPSEvent"),
    (336, "ECGSummary"),
    (337, "ECGRawSample"),
    (338, "ECGSmoothSample"),
    (346, "SleepAssessment"),
    (356, "FunctionalMetrics"),
    (358, "RaceEvent"),
    (369, "TrainingReadiness"),
    (370, "HRVStatusSummary"),
    (371, "HRVValue"),
    (372, "RawBBI"),
    (375, "DeviceAuxBatteryInfo"),
    (376, "HSAGyroscopeData"),
    (378, "TrainingLoad"),
    (379, "SleepSchedule"),
    (382, "SleepRestlessMoments"),
    (387, "ChronoShotSession"),
    (388, "ChronoShotData"),
    (389, "HSAConfigurationData"),
    (393, "DiveApneaAlarm"),
    (394, "CPEStatus"),
    (398, "SkinTempOvernight"),
    (402, "HillScore"),
    (403, "EnduranceScore"),
    (409, "HSAWristTemperatureData"),
    (412, "NapEvent"),
    (428, "WorkoutSchedule"),
    (470, "SleepDisruptionSeverityPeriod"),
    (471, "SleepDisruptionOvernightSeverity"),
];

pub static DIVE_SUMMARY: TableDef = TableDef {
    groups: ["Garmin", "DiveSummary", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ReferenceMesg", &[PrintMap(MESG_NUM)]),
        tag(1, "ReferenceIndex", &[]),
        tag(2, "AvgDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(3, "MaxDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "SurfaceInterval", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(5, "StartCns", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(6, "EndCns", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(7, "StartN2", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(8, "EndN2", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(9, "O2Toxicity", &[PrintConv(|v, _| cat![v, " OTUs"])]),
        tag(10, "DiveNumber", &[]),
        tag(11, "BottomTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(12, "AvgPressureSac", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " bar/min"])]),
        tag(13, "AvgVolumeSac", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " L/min"])]),
        tag(14, "AvgRmv", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " L/min"])]),
        tag(15, "DescentTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(16, "AscentTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(17, "AvgAscentRate", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(22, "AvgDescentRate", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(23, "MaxAscentRate", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(24, "MaxDescentRate", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(25, "HangTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
    ],
    ..TableDef::new("Garmin::DiveSummary")
};

pub static ECG_RAW_SAMPLE: TableDef = TableDef {
    groups: ["Garmin", "ECGRawSample", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Value", &[])],
    ..TableDef::new("Garmin::ECGRawSample")
};

pub static ECG_SMOOTH_SAMPLE: TableDef = TableDef {
    groups: ["Garmin", "ECGSmoothSample", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Value", &[])],
    ..TableDef::new("Garmin::ECGSmoothSample")
};

pub static ECG_SUMMARY: TableDef = TableDef {
    groups: ["Garmin", "ECGSummary", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(2, "RawSampleRate", &[]),
        tag(3, "SmoothSampleRate", &[]),
        tag(4, "ECGTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(5, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(7, "AverageHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(11, "SampleTime", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(12, "SDRRHRV", &[PrintConv(|v, _| cat![v, " ms"])]),
    ],
    ..TableDef::new("Garmin::ECGSummary")
};

pub static EPO_STATUS: TableDef = TableDef {
    groups: ["Garmin", "EPOStatus", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Status", &[PrintMap(EPO_CPE_STATUS)]),
        tag(1, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(2, "EndTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Garmin::EPOStatus")
};

pub static ENDURANCE_SCORE_LEVEL: Names = &[
    (1, "Recreational"),
    (2, "Intermediate"),
    (3, "Trained"),
    (4, "Well-trained"),
    (5, "Expert"),
    (6, "Superior"),
    (7, "Elite"),
];

pub static ENDURANCE_SCORE: TableDef = TableDef {
    groups: ["Garmin", "EnduranceScore", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "EnduranceScore", &[]),
        tag(1, "Level", &[PrintMap(ENDURANCE_SCORE_LEVEL)]),
        tag(3, "LowerBoundIntermediate", &[]),
        tag(4, "LowerBoundTrained", &[]),
        tag(5, "LowerBoundWellTrained", &[]),
        tag(6, "LowerBoundExpert", &[]),
        tag(7, "LowerBoundSuperior", &[]),
        tag(8, "LowerBoundElite", &[]),
    ],
    ..TableDef::new("Garmin::EnduranceScore")
};

pub static ACTIVITY_TYPE: Names = &[
    (0, "Generic"),
    (1, "Running"),
    (2, "Cycling"),
    (3, "Transition"),
    (4, "Fitness Equipment"),
    (5, "Swimming"),
    (6, "Walking"),
    (8, "Sedentary"),
    (254, "All"),
];

pub static RADAR_THREAT_LEVEL_TYPE: Names = &[
    (0, "Threat Unknown"),
    (1, "Threat None"),
    (2, "Threat Approaching"),
    (3, "Threat Approaching Fast"),
];

pub static EVENT: TableDef = TableDef {
    groups: ["Garmin", "Event", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Event", &[PrintMap(EVENT_ENUM)]),
        tag(1, "EventType", &[PrintMap(EVENT_TYPE)]),
        tag(2, "Data16", &[]),
        tag(3, "Data", &[]),
        tag(4, "EventGroup", &[]),
        tag(7, "Score", &[]),
        tag(8, "OpponentScore", &[]),
        tag(9, "FrontGearNum", &[]),
        tag(10, "FrontGear", &[]),
        tag(11, "RearGearNum", &[]),
        tag(12, "RearGear", &[]),
        tag(13, "DeviceIndex", &[]),
        tag(14, "ActivityType", &[PrintMap(ACTIVITY_TYPE)]),
        tag(15, "StartTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(21, "RadarThreatLevelMax", &[PrintMap(RADAR_THREAT_LEVEL_TYPE)]),
        tag(22, "RadarThreatCount", &[]),
        tag(23, "RadarThreatAvgApproachSpeed", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(24, "RadarThreatMaxApproachSpeed", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " m/s"])]),
    ],
    ..TableDef::new("Garmin::Event")
};

pub static EXD_DATA_UNITS: Names = &[
    (0, "No Units"),
    (1, "laps"),
    (2, "mph"),
    (3, "km/h"),
    (4, "ft/h"),
    (5, "m/h"),
    (6, "C"),
    (7, "F"),
    (8, "Zone"),
    (9, "Gear"),
    (10, "RPM"),
    (11, "BPM"),
    (12, "degrees"),
    (13, "mm"),
    (14, "m"),
    (15, "km"),
    (16, "ft"),
    (17, "yards"),
    (18, "kilofeet"),
    (19, "miles"),
    (20, "time"),
    (21, "Enum Turn Type"),
    (22, "%"),
    (23, "W"),
    (24, "W/kg"),
    (25, "Enum Battery Status"),
    (26, "Enum Bike Light Beam Angle Mode"),
    (27, "Enum Bike Light Battery Status"),
    (28, "Enum Bike Light Network Config Type"),
    (29, "Lights"),
    (30, "s"),
    (31, "minutes"),
    (32, "hours"),
    (33, "Calories"),
    (34, "kJ"),
    (35, "ms"),
    (36, "s/mile"),
    (37, "s/km"),
    (38, "cm"),
    (39, "Enum Course Point"),
    (40, "bradians"),
    (41, "Enum Sport"),
    (42, "inches Hg"),
    (43, "mm Hg"),
    (44, "mbar"),
    (45, "hPa"),
    (46, "ft/min"),
    (47, "m/min"),
    (48, "m/s"),
    (49, "Eight Cardinal"),
];

pub static EXD_QUALIFIERS: Names = &[
    (0, "No Qualifier"),
    (1, "Instantaneous"),
    (2, "Average"),
    (3, "Lap"),
    (4, "Maximum"),
    (5, "Maximum Average"),
    (6, "Maximum Lap"),
    (7, "Last Lap"),
    (8, "Average Lap"),
    (9, "To Destination"),
    (10, "To Go"),
    (11, "To Next"),
    (12, "Next Course Point"),
    (13, "Total"),
    (14, "Three Second Average"),
    (15, "Ten Second Average"),
    (16, "Thirty Second Average"),
    (17, "Percent Maximum"),
    (18, "Percent Maximum Average"),
    (19, "Lap Percent Maximum"),
    (20, "Elapsed"),
    (21, "Sunrise"),
    (22, "Sunset"),
    (23, "Compared To Virtual Partner"),
    (24, "Maximum 24h"),
    (25, "Minimum 24h"),
    (26, "Minimum"),
    (27, "First"),
    (28, "Second"),
    (29, "Third"),
    (30, "Shifter"),
    (31, "Last Sport"),
    (32, "Moving"),
    (33, "Stopped"),
    (34, "Estimated Total"),
    (242, "Zone 9"),
    (243, "Zone 8"),
    (244, "Zone 7"),
    (245, "Zone 6"),
    (246, "Zone 5"),
    (247, "Zone 4"),
    (248, "Zone 3"),
    (249, "Zone 2"),
    (250, "Zone 1"),
];

pub static EXD_DESCRIPTORS: Names = &[
    (0, "Bike Light Battery Status"),
    (1, "Beam Angle Status"),
    (2, "Batery Level"),
    (3, "Light Network Mode"),
    (4, "Number Lights Connected"),
    (5, "Cadence"),
    (6, "Distance"),
    (7, "Estimated Time Of Arrival"),
    (8, "Heading"),
    (9, "time"),
    (10, "Battery Level"),
    (11, "Trainer Resistance"),
    (12, "Trainer Target Power"),
    (13, "Time Seated"),
    (14, "Time Standing"),
    (15, "Elevation"),
    (16, "Grade"),
    (17, "Ascent"),
    (18, "Descent"),
    (19, "Vertical Speed"),
    (20, "Di2 Battery Level"),
    (21, "Front Gear"),
    (22, "Rear Gear"),
    (23, "Gear Ratio"),
    (24, "Heart Rate"),
    (25, "Heart Rate Zone"),
    (26, "Time In Heart Rate Zone"),
    (27, "Heart Rate Reserve"),
    (28, "Calories"),
    (29, "GPS Accuracy"),
    (30, "GPS Signal Strength"),
    (31, "Temperature"),
    (32, "Time Of Day"),
    (33, "Balance"),
    (34, "Pedal Smoothness"),
    (35, "Power"),
    (36, "Functional Threshold Power"),
    (37, "Intensity Factor"),
    (38, "Work"),
    (39, "Power Ratio"),
    (40, "Normalized Power"),
    (41, "Training Stress Score"),
    (42, "Time On Zone"),
    (43, "Speed"),
    (44, "laps"),
    (45, "Reps"),
    (46, "Workout Step"),
    (47, "Course Distance"),
    (48, "Navigation Distance"),
    (49, "Course Estimated Time Of Arrival"),
    (50, "Navigation Estimated Time Of Arrival"),
    (51, "Course Time"),
    (52, "Navigation Time"),
    (53, "Course Heading"),
    (54, "Navigation Heading"),
    (55, "Power Zone"),
    (56, "Torque Effectiveness"),
    (57, "Timer Time"),
    (58, "Power Weight Ratio"),
    (59, "Left Platform Center Offset"),
    (60, "Right Platform Center Offset"),
    (61, "Left Power Phase Start Angle"),
    (62, "Right Power Phase Start Angle"),
    (63, "Left Power Phase Finish Angle"),
    (64, "Right Power Phase Finish Angle"),
    (65, "Gears"),
    (66, "Pace"),
    (67, "Training Effect"),
    (68, "Vertical Oscillation"),
    (69, "Vertical Ratio"),
    (70, "Ground Contact Time"),
    (71, "Left Ground Contact Time Balance"),
    (72, "Right Ground Contact Time Balance"),
    (73, "Stride Length"),
    (74, "Running Cadence"),
    (75, "Performance Condition"),
    (76, "Course Type"),
    (77, "Time In Power Zone"),
    (78, "Navigation Turn"),
    (79, "Course Location"),
    (80, "Navigation Location"),
    (81, "Compass"),
    (82, "Gear Combo"),
    (83, "Muscle Oxygen"),
    (84, "Icon"),
    (85, "Compass Heading"),
    (86, "GPS Heading"),
    (87, "GPS Elevation"),
    (88, "Anaerobic Training Effect"),
    (89, "Course"),
    (90, "Off Course"),
    (91, "Glide Ratio"),
    (92, "Vertical Distance"),
    (93, "Vmg"),
    (94, "Ambient Pressure"),
    (95, "Pressure"),
    (96, "Vam"),
];

pub static EXD_DATA_CONCEPT_CONFIGURATION: TableDef = TableDef {
    groups: ["Garmin", "ExdDataConceptConfig", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ScreenIndex", &[]),
        tag(1, "ConceptField", &[]),
        tag(2, "FieldID", &[]),
        tag(3, "ConceptIndex", &[]),
        tag(4, "DataPage", &[]),
        tag(5, "ConceptKey", &[]),
        tag(6, "Scaling", &[]),
        tag(8, "DataUnits", &[PrintMap(EXD_DATA_UNITS)]),
        tag(9, "Qualifier", &[PrintMap(EXD_QUALIFIERS)]),
        tag(10, "Descriptor", &[PrintMap(EXD_DESCRIPTORS)]),
        tag(11, "IsSigned", &[]),
    ],
    ..TableDef::new("Garmin::ExdDataConceptConfiguration")
};

pub static EXD_DISPLAY_TYPE: Names = &[
    (0, "Numerical"),
    (1, "Simple"),
    (2, "Graph"),
    (3, "Bar"),
    (4, "Circle Graph"),
    (5, "Virtual Partner"),
    (6, "Balance"),
    (7, "String List"),
    (8, "String"),
    (9, "Simple Dynamic Icon"),
    (10, "Gauge"),
];

pub static EXD_DATA_FIELD_CONFIGURATION: TableDef = TableDef {
    groups: ["Garmin", "ExdDataFieldConfig", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ScreenIndex", &[]),
        tag(1, "ConceptField", &[]),
        tag(2, "FieldID", &[]),
        tag(3, "ConceptCount", &[]),
        tag(4, "DisplayType", &[PrintMap(EXD_DISPLAY_TYPE)]),
        tag(5, "Title", &[]),
    ],
    ..TableDef::new("Garmin::ExdDataFieldConfiguration")
};

pub static EXD_LAYOUT: Names = &[
    (0, "Full Screen"),
    (1, "Half Vertical"),
    (2, "Half Horizontal"),
    (3, "Half Vertical Right Split"),
    (4, "Half Horizontal Bottom Split"),
    (5, "Full Quarter Split"),
    (6, "Half Vertical Left Split"),
    (7, "Half Horizontal Top Split"),
    (8, "Dynamic"),
];

pub static EXD_SCREEN_CONFIGURATION: TableDef = TableDef {
    groups: ["Garmin", "ExdScreenConfig", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ScreenIndex", &[]),
        tag(1, "FieldCount", &[]),
        tag(2, "Layout", &[PrintMap(EXD_LAYOUT)]),
        tag(3, "ScreenEnabled", &[]),
    ],
    ..TableDef::new("Garmin::ExdScreenConfiguration")
};

pub static EXERCISE_CATEGORY: Names = &[
    (0, "Bench Press"),
    (1, "Calf Raise"),
    (2, "Cardio"),
    (3, "Carry"),
    (4, "Chop"),
    (5, "Core"),
    (6, "Crunch"),
    (7, "Curl"),
    (8, "Deadlift"),
    (9, "Flye"),
    (10, "Hip Raise"),
    (11, "Hip Stability"),
    (12, "Hip Swing"),
    (13, "Hyperextension"),
    (14, "Lateral Raise"),
    (15, "Leg Curl"),
    (16, "Leg Raise"),
    (17, "Lunge"),
    (18, "Olympic Lift"),
    (19, "Plank"),
    (20, "Plyo"),
    (21, "Pull Up"),
    (22, "Push Up"),
    (23, "Row"),
    (24, "Shoulder Press"),
    (25, "Shoulder Stability"),
    (26, "Shrug"),
    (27, "Sit Up"),
    (28, "Squat"),
    (29, "Total Body"),
    (30, "Triceps Extension"),
    (31, "Warm Up"),
    (32, "Run"),
    (33, "Bike"),
    (34, "Cardio Sensors"),
    (35, "Move"),
    (36, "Pose"),
    (37, "Banded Exercises"),
    (38, "Battle Rope"),
    (39, "Elliptical"),
    (40, "Floor Climb"),
    (41, "Indoor Bike"),
    (42, "Indoor Row"),
    (43, "Ladder"),
    (44, "Sandbag"),
    (45, "Sled"),
    (46, "Sledge Hammer"),
    (47, "Stair Stepper"),
    (49, "Suspension"),
    (50, "Tire"),
    (52, "Run Indoor"),
    (53, "Bike Outdoor"),
    (65534, "Unknown"),
];

pub static EXERCISE_TITLE: TableDef = TableDef {
    groups: ["Garmin", "ExerciseTitle", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ExerciseCategory", &[PrintMap(EXERCISE_CATEGORY)]),
        tag(1, "ExerciseName", &[]),
        tag(2, "WktStepName", &[]),
    ],
    ..TableDef::new("Garmin::ExerciseTitle")
};

/// Table of all supported Garmin FIT messages.
pub static FIT: TableDef = TableDef {
    groups: ["Garmin", "File", "Other"],
    more: &[("VARS", Data::Map(&[
        ("ALPHA_FIRST", Data::Int(1)),
        ("ID_FMT", Data::Str("dec")),
        ("NO_LOOKUP", Data::Int(1)),
    ]))],
    tags: &[
        tag(0, "FileID", &[Unknown, SubTable(&FILE_ID)]),
        tag(1, "Capabilities", &[Unknown, SubTable(&CAPABILITIES)]),
        tag(2, "DeviceSettings", &[Unknown, SubTable(&DEVICE_SETTINGS)]),
        tag(3, "UserProfile", &[Unknown, SubTable(&USER_PROFILE)]),
        tag(4, "HRMProfile", &[Unknown, SubTable(&HRM_PROFILE)]),
        tag(5, "SDMProfile", &[Unknown, SubTable(&SDM_PROFILE)]),
        tag(6, "BikeProfile", &[Unknown, SubTable(&BIKE_PROFILE)]),
        tag(7, "ZonesTarget", &[Unknown, SubTable(&ZONES_TARGET)]),
        tag(8, "HRZone", &[Unknown, SubTable(&HR_ZONE)]),
        tag(9, "PowerZone", &[Unknown, SubTable(&POWER_ZONE)]),
        tag(10, "MetZone", &[Unknown, SubTable(&MET_ZONE)]),
        tag(12, "Sport", &[Unknown, SubTable(&SPORT)]),
        tag(13, "TrainingSettings", &[Unknown, SubTable(&TRAINING_SETTINGS)]),
        tag(14, "DataScreen", &[Unknown, SubTable(&DATA_SCREEN)]),
        tag(15, "Goal", &[Unknown, SubTable(&GOAL)]),
        tag(16, "Alert", &[Unknown, SubTable(&ALERT)]),
        tag(17, "RangeAlert", &[Unknown, SubTable(&RANGE_ALERT)]),
        tag(18, "Session", &[SubTable(&SESSION)]),
        tag(19, "Lap", &[SubTable(&LAP)]),
        tag(20, "Record", &[SubTable(&RECORD)]),
        tag(21, "Event", &[Unknown, SubTable(&EVENT)]),
        tag(22, "DeviceUsed", &[Unknown, SubTable(&DEVICE_USED)]),
        tag(23, "DeviceInfo", &[Unknown, SubTable(&DEVICE_INFO)]),
        tag(26, "Workout", &[Unknown, SubTable(&WORKOUT)]),
        tag(27, "WorkoutStep", &[Unknown, SubTable(&WORKOUT_STEP)]),
        tag(28, "Schedule", &[Unknown, SubTable(&SCHEDULE)]),
        tag(29, "Location", &[Unknown, SubTable(&LOCATION)]),
        tag(30, "WeightScale", &[Unknown, SubTable(&WEIGHT_SCALE)]),
        tag(31, "Course", &[Unknown, SubTable(&COURSE)]),
        tag(32, "CoursePoint", &[SubTable(&COURSE_POINT)]),
        tag(33, "Totals", &[Unknown, SubTable(&TOTALS)]),
        tag(34, "Activity", &[Unknown, SubTable(&ACTIVITY)]),
        tag(35, "Software", &[Unknown, SubTable(&SOFTWARE)]),
        tag(37, "FileCapabilities", &[Unknown, SubTable(&FILE_CAPABILITIES)]),
        tag(38, "MesgCapabilities", &[Unknown, SubTable(&MESG_CAPABILITIES)]),
        tag(39, "FieldCapabilities", &[Unknown, SubTable(&FIELD_CAPABILITIES)]),
        tag(49, "FileCreator", &[Unknown, SubTable(&FILE_CREATOR)]),
        tag(51, "BloodPressure", &[Unknown, SubTable(&BLOOD_PRESSURE)]),
        tag(53, "SpeedZone", &[Unknown, SubTable(&SPEED_ZONE)]),
        tag(55, "Monitoring", &[Unknown, SubTable(&MONITORING)]),
        tag(70, "MapLayer", &[Unknown, SubTable(&MAP_LAYER)]),
        tag(71, "Routing", &[Unknown, SubTable(&ROUTING)]),
        tag(72, "TrainingFile", &[Unknown, SubTable(&TRAINING_FILE)]),
        tag(78, "HRV", &[Unknown, SubTable(&HRV)]),
        tag(79, "UserMetrics", &[Unknown, SubTable(&USER_METRICS)]),
        tag(80, "AntRx", &[Unknown, SubTable(&ANT_RX)]),
        tag(81, "AntTx", &[Unknown, SubTable(&ANT_TX)]),
        tag(82, "AntChannelID", &[Unknown, SubTable(&ANT_CHANNEL_ID)]),
        tag(89, "OpenWaterEvent", &[Unknown, SubTable(&OPEN_WATER_EVENT)]),
        tag(101, "Length", &[Unknown, SubTable(&LENGTH)]),
        tag(103, "MonitoringInfo", &[Unknown, SubTable(&MONITORING_INFO)]),
        tag(104, "DeviceStatus", &[Unknown, SubTable(&DEVICE_STATUS)]),
        tag(105, "Pad", &[Unknown]),
        tag(106, "SlaveDevice", &[Unknown, SubTable(&SLAVE_DEVICE)]),
        tag(113, "BestEffort", &[Unknown, SubTable(&BEST_EFFORT)]),
        tag(114, "PersonalRecord", &[Unknown, SubTable(&PERSONAL_RECORD)]),
        tag(127, "Connectivity", &[Unknown, SubTable(&CONNECTIVITY)]),
        tag(128, "WeatherConditions", &[SubTable(&WEATHER_CONDITIONS)]),
        tag(129, "WeatherAlert", &[Unknown, SubTable(&WEATHER_ALERT)]),
        tag(131, "CadenceZone", &[Unknown, SubTable(&CADENCE_ZONE)]),
        tag(132, "HR", &[Unknown, SubTable(&HR)]),
        tag(140, "ActivityMetrics", &[Unknown, SubTable(&ACTIVITY_METRICS)]),
        tag(141, "EPOStatus", &[Unknown, SubTable(&EPO_STATUS)]),
        tag(142, "SegmentLap", &[SubTable(&SEGMENT_LAP)]),
        tag(143, "MultisportSettings", &[Unknown, SubTable(&MULTISPORT_SETTINGS)]),
        tag(144, "MultisportActivity", &[Unknown, SubTable(&MULTISPORT_ACTIVITY)]),
        tag(145, "MemoGlob", &[Unknown, SubTable(&MEMO_GLOB)]),
        tag(147, "SensorSettings", &[Unknown, SubTable(&SENSOR_SETTINGS)]),
        tag(148, "SegmentID", &[Unknown, SubTable(&SEGMENT_ID)]),
        tag(149, "SegmentLeaderboardEntry", &[Unknown, SubTable(&SEGMENT_LEADERBOARD_ENTRY)]),
        tag(150, "SegmentPoint", &[SubTable(&SEGMENT_POINT)]),
        tag(151, "SegmentFile", &[Unknown, SubTable(&SEGMENT_FILE)]),
        tag(152, "Metronome", &[Unknown, SubTable(&METRONOME)]),
        tag(158, "WorkoutSession", &[Unknown, SubTable(&WORKOUT_SESSION)]),
        tag(159, "WatchfaceSettings", &[Unknown, SubTable(&WATCHFACE_SETTINGS)]),
        tag(160, "GPS", &[SubTable(&GPS)]),
        tag(161, "CameraEvent", &[Unknown, SubTable(&CAMERA_EVENT)]),
        tag(162, "TimeStampCorrelation", &[Unknown, SubTable(&TIME_STAMP_CORRELATION)]),
        tag(164, "GyroscopeData", &[Unknown, SubTable(&GYROSCOPE_DATA)]),
        tag(165, "AccelerometerData", &[Unknown, SubTable(&ACCELEROMETER_DATA)]),
        tag(167, "ThreeDSensorCalibration", &[Unknown, SubTable(&THREE_D_SENSOR_CALIBRATION)]),
        tag(169, "VideoFrame", &[Unknown, SubTable(&VIDEO_FRAME)]),
        tag(170, "ConnectIQField", &[Unknown, SubTable(&CONNECT_IQ_FIELD)]),
        tag(173, "Clubs", &[Unknown, SubTable(&CLUBS)]),
        tag(174, "OBDIIData", &[Unknown, SubTable(&OBDII_DATA)]),
        tag(177, "NMEASentence", &[Unknown, SubTable(&NMEA_SENTENCE)]),
        tag(178, "AviationAttitude", &[Unknown, SubTable(&AVIATION_ATTITUDE)]),
        tag(184, "Video", &[Unknown, SubTable(&VIDEO)]),
        tag(185, "VideoTitle", &[Unknown, SubTable(&VIDEO_TITLE)]),
        tag(186, "VideoDescription", &[Unknown, SubTable(&VIDEO_DESCRIPTION)]),
        tag(187, "VideoClip", &[Unknown, SubTable(&VIDEO_CLIP)]),
        tag(188, "OHRSettings", &[Unknown, SubTable(&OHR_SETTINGS)]),
        tag(189, "WaypointHandling", &[Unknown, SubTable(&WAYPOINT_HANDLING)]),
        tag(190, "GolfCourse", &[Unknown, SubTable(&GOLF_COURSE)]),
        tag(191, "GolfStats", &[Unknown, SubTable(&GOLF_STATS)]),
        tag(192, "Score", &[Unknown, SubTable(&SCORE)]),
        tag(193, "Hole", &[Unknown, SubTable(&HOLE)]),
        tag(194, "Shot", &[Unknown, SubTable(&SHOT)]),
        tag(200, "ExdScreenConfiguration", &[Unknown, SubTable(&EXD_SCREEN_CONFIGURATION)]),
        tag(201, "ExdDataFieldConfiguration", &[Unknown, SubTable(&EXD_DATA_FIELD_CONFIGURATION)]),
        tag(202, "ExdDataConceptConfiguration", &[Unknown, SubTable(&EXD_DATA_CONCEPT_CONFIGURATION)]),
        tag(206, "FieldDescription", &[Unknown, SubTable(&FIELD_DESCRIPTION)]),
        tag(207, "DeveloperDataID", &[Unknown, SubTable(&DEVELOPER_DATA_ID)]),
        tag(208, "MagnetometerData", &[Unknown, SubTable(&MAGNETOMETER_DATA)]),
        tag(209, "BarometerData", &[Unknown, SubTable(&BAROMETER_DATA)]),
        tag(210, "OneDSensorCalibration", &[Unknown, SubTable(&ONE_D_SENSOR_CALIBRATION)]),
        tag(211, "MonitoringHRData", &[Unknown, SubTable(&MONITORING_HR_DATA)]),
        tag(216, "TimeInZone", &[Unknown, SubTable(&TIME_IN_ZONE)]),
        tag(222, "AlarmSettings", &[Unknown, SubTable(&ALARM_SETTINGS)]),
        tag(225, "Set", &[Unknown, SubTable(&SET)]),
        tag(227, "StressLevel", &[Unknown, SubTable(&STRESS_LEVEL)]),
        tag(229, "MaxMetData", &[Unknown, SubTable(&MAX_MET_DATA)]),
        tag(243, "MusicInfo", &[Unknown, SubTable(&MUSIC_INFO)]),
        tag(258, "DiveSettings", &[Unknown, SubTable(&DIVE_SETTINGS)]),
        tag(259, "DiveGas", &[Unknown, SubTable(&DIVE_GAS)]),
        tag(262, "DiveAlarm", &[Unknown, SubTable(&DIVE_ALARM)]),
        tag(264, "ExerciseTitle", &[Unknown, SubTable(&EXERCISE_TITLE)]),
        tag(268, "DiveSummary", &[Unknown, SubTable(&DIVE_SUMMARY)]),
        tag(269, "SPO2Data", &[Unknown, SubTable(&SPO2_DATA)]),
        tag(273, "SleepDataInfo", &[Unknown, SubTable(&SLEEP_DATA_INFO)]),
        tag(275, "SleepLevel", &[Unknown, SubTable(&SLEEP_LEVEL)]),
        tag(285, "Jump", &[SubTable(&JUMP)]),
        tag(289, "AADAccelFeatures", &[Unknown, SubTable(&AAD_ACCEL_FEATURES)]),
        tag(290, "BeatIntervals", &[Unknown, SubTable(&BEAT_INTERVALS)]),
        tag(297, "RespirationRate", &[Unknown, SubTable(&RESPIRATION_RATE)]),
        tag(302, "HSAAccelerometerData", &[Unknown, SubTable(&HSA_ACCELEROMETER_DATA)]),
        tag(304, "HSAStepData", &[Unknown, SubTable(&HSA_STEP_DATA)]),
        tag(305, "HSA_SPO2Data", &[Unknown, SubTable(&HSA_SPO2_DATA)]),
        tag(306, "HSAStressData", &[Unknown, SubTable(&HSA_STRESS_DATA)]),
        tag(307, "HSARespirationData", &[Unknown, SubTable(&HSA_RESPIRATION_DATA)]),
        tag(308, "HSAHeartRateData", &[Unknown, SubTable(&HSA_HEART_RATE_DATA)]),
        tag(309, "MtbCx", &[Unknown, SubTable(&MTB_CX)]),
        tag(310, "Race", &[Unknown, SubTable(&RACE)]),
        tag(311, "SplitTime", &[Unknown, SubTable(&SPLIT_TIME)]),
        tag(312, "Split", &[SubTable(&SPLIT)]),
        tag(313, "SplitSummary", &[Unknown, SubTable(&SPLIT_SUMMARY)]),
        tag(314, "HSABodyBatteryData", &[Unknown, SubTable(&HSA_BODY_BATTERY_DATA)]),
        tag(315, "HSAEvent", &[Unknown, SubTable(&HSA_EVENT)]),
        tag(317, "ClimbPro", &[SubTable(&CLIMB_PRO)]),
        tag(319, "TankUpdate", &[Unknown, SubTable(&TANK_UPDATE)]),
        tag(321, "PowerMode", &[Unknown, SubTable(&POWER_MODE)]),
        tag(323, "TankSummary", &[Unknown, SubTable(&TANK_SUMMARY)]),
        tag(326, "GPSEvent", &[Unknown, SubTable(&GPS_EVENT)]),
        tag(336, "ECGSummary", &[Unknown, SubTable(&ECG_SUMMARY)]),
        tag(337, "ECGRawSample", &[Unknown, SubTable(&ECG_RAW_SAMPLE)]),
        tag(338, "ECGSmoothSample", &[Unknown, SubTable(&ECG_SMOOTH_SAMPLE)]),
        tag(346, "SleepAssessment", &[Unknown, SubTable(&SLEEP_ASSESSMENT)]),
        tag(356, "FunctionalMetrics", &[Unknown, SubTable(&FUNCTIONAL_METRICS)]),
        tag(358, "RaceEvent", &[Unknown, SubTable(&RACE_EVENT)]),
        tag(369, "TrainingReadiness", &[Unknown, SubTable(&TRAINING_READINESS)]),
        tag(370, "HRVStatusSummary", &[Unknown, SubTable(&HRV_STATUS_SUMMARY)]),
        tag(371, "HRVValue", &[Unknown, SubTable(&HRV_VALUE)]),
        tag(372, "RawBBI", &[Unknown, SubTable(&RAW_BBI)]),
        tag(375, "DeviceAuxBatteryInfo", &[Unknown, SubTable(&DEVICE_AUX_BATTERY_INFO)]),
        tag(376, "HSAGyroscopeData", &[Unknown, SubTable(&HSA_GYROSCOPE_DATA)]),
        tag(378, "TrainingLoad", &[Unknown, SubTable(&TRAINING_LOAD)]),
        tag(379, "SleepSchedule", &[Unknown, SubTable(&SLEEP_SCHEDULE)]),
        tag(382, "SleepRestlessMoments", &[Unknown, SubTable(&SLEEP_RESTLESS_MOMENTS)]),
        tag(387, "ChronoShotSession", &[Unknown, SubTable(&CHRONO_SHOT_SESSION)]),
        tag(388, "ChronoShotData", &[Unknown, SubTable(&CHRONO_SHOT_DATA)]),
        tag(389, "HSAConfigurationData", &[Unknown, SubTable(&HSA_CONFIGURATION_DATA)]),
        tag(393, "DiveApneaAlarm", &[Unknown, SubTable(&DIVE_APNEA_ALARM)]),
        tag(394, "CPEStatus", &[Unknown, SubTable(&CPE_STATUS)]),
        tag(398, "SkinTempOvernight", &[Unknown, SubTable(&SKIN_TEMP_OVERNIGHT)]),
        tag(402, "HillScore", &[Unknown, SubTable(&HILL_SCORE)]),
        tag(403, "EnduranceScore", &[Unknown, SubTable(&ENDURANCE_SCORE)]),
        tag(409, "HSAWristTemperatureData", &[Unknown, SubTable(&HSA_WRIST_TEMPERATURE_DATA)]),
        tag(412, "NapEvent", &[Unknown, SubTable(&NAP_EVENT)]),
        tag(428, "WorkoutSchedule", &[Unknown, SubTable(&WORKOUT_SCHEDULE)]),
        tag(470, "SleepDisruptionSeverityPeriod", &[Unknown, SubTable(&SLEEP_DISRUPTION_SEVERITY_PERIOD)]),
        tag(471, "SleepDisruptionOvernightSeverity", &[Unknown, SubTable(&SLEEP_DISRUPTION_OVERNIGHT_SEVERITY)]),
        key("Common", "Common", &[Set("Hidden", Data::Int(2)), SubTable(&COMMON)]),
        key("vers", "ProtocolVersion", &[]),
    ],
    ..TableDef::new("Garmin::FIT")
};

/// FIT enumerated types. First we start with the documented types.
pub static FILE: Names = &[
    (1, "Device"),
    (2, "Settings"),
    (3, "Sport"),
    (4, "Activity"),
    (5, "Workout"),
    (6, "Course"),
    (7, "Schedules"),
    (8, "Locations"),
    (9, "Weight"),
    (10, "Totals"),
    (11, "Goals"),
    (14, "Blood Pressure"),
    (15, "Monitoring A"),
    (20, "Activity Summary"),
    (28, "Monitoring Daily"),
    (29, "Records"),
    (32, "Monitoring B"),
    (33, "Multi Sport"),
    (34, "Segment"),
    (35, "Segment List"),
    (37, "Clubs"),
    (38, "Score Card"),
    (40, "Exd Configuration"),
    (44, "Metrics"),
    (49, "Sleep"),
    (54, "Chrono Shot Session"),
    (56, "Pace Band"),
    (61, "ECG"),
    (65, "Calendar"),
    (68, "HRV Status"),
    (72, "LHA Backup"),
    (74, "PTD Backup"),
    (77, "Schedule"),
];

pub static FIELD_CAPABILITIES: TableDef = TableDef {
    groups: ["Garmin", "FieldCaps", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "File", &[PrintMap(FILE)]),
        tag(1, "MesgNum", &[PrintMap(MESG_NUM)]),
        tag(2, "FieldNum", &[]),
        tag(3, "Count", &[]),
    ],
    ..TableDef::new("Garmin::FieldCapabilities")
};

pub static FIT_BASE_TYPE: Names = &[
    (0, "enum"),
    (1, "sint8"),
    (2, "uint8"),
    (7, "string"),
    (10, "uint8z"),
    (13, "byte"),
    (131, "sint16"),
    (132, "uint16"),
    (133, "sint32"),
    (134, "uint32"),
    (136, "float32"),
    (137, "float64"),
    (139, "uint16z"),
    (140, "uint32z"),
    (142, "sint64"),
    (143, "uint64"),
    (144, "uint64z"),
];

pub static FIT_BASE_UNIT: Names = &[(0, "Other"), (1, "Kilogram"), (2, "Pound")];

pub static FIELD_DESCRIPTION: TableDef = TableDef {
    groups: ["Garmin", "FieldDescr", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "DeveloperDataIndex", &[]),
        tag(1, "FieldDefinitionNumber", &[]),
        tag(2, "FitBaseTypeID", &[PrintMap(FIT_BASE_TYPE)]),
        tag(3, "FieldName", &[]),
        tag(4, "Array", &[]),
        tag(5, "Components", &[]),
        tag(6, "Scale", &[]),
        tag(7, "Offset", &[]),
        tag(8, "Units", &[]),
        tag(9, "Bits", &[]),
        tag(10, "Accumulate", &[]),
        tag(13, "FitBaseUnitID", &[PrintMap(FIT_BASE_UNIT)]),
        tag(14, "NativeMesgNum", &[PrintMap(MESG_NUM)]),
        tag(15, "NativeFieldNum", &[]),
    ],
    ..TableDef::new("Garmin::FieldDescription")
};

pub static FILE_FLAGS: Names = &[(1, "Read"), (2, "Write"), (3, "Erase")];

pub static FILE_CAPABILITIES: TableDef = TableDef {
    groups: ["Garmin", "FileCaps", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "FileCapabilitiesType", &[PrintMap(FILE)]),
        tag(1, "Flags", &[PrintBits(FILE_FLAGS)]),
        tag(2, "Directory", &[]),
        tag(3, "MaxCount", &[]),
        tag(4, "MaxSize", &[PrintConv(|v, _| cat![v, " bytes"])]),
    ],
    ..TableDef::new("Garmin::FileCapabilities")
};

pub static FILE_CREATOR: TableDef = TableDef {
    groups: ["Garmin", "FileCreator", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "SoftwareVersion", &[]), tag(1, "HardwareVersion", &[])],
    ..TableDef::new("Garmin::FileCreator")
};

/// This first group of tables are from the offical Garmin documentation.
pub static FILE_ID: TableDef = TableDef {
    groups: ["Garmin", "FileID", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "FITFileType", &[PrintMap(FILE)]),
        tag(1, "Manufacturer", &[PrintMap(MANUFACTURER)]),
        tag(2, "Product", &[]),
        tag(3, "SerialNumber", &[]),
        tag(4, "TimeCreated", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(5, "Number", &[]),
        tag(8, "ProductName", &[]),
    ],
    ..TableDef::new("Garmin::FileID")
};

pub static FUNCTIONAL_METRICS: TableDef = TableDef {
    groups: ["Garmin", "FunctionalMetrics", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(4, "FunctionalThresholdPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(7, "RunningLactateThresholdPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(8, "RunningLactateThresholdHR", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(9, "CyclingLactaceThresholdHR", &[PrintConv(|v, _| cat![v, " bpm"])]),
    ],
    ..TableDef::new("Garmin::FunctionalMetrics")
};

pub static GPS: TableDef = TableDef {
    groups: ["Garmin", "GPS", "Location"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "GPSLatitude", &[
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(2, "GPSLongitude", &[
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(3, "GPSAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "GPSSpeed", &[ValueConv(|v, _| v * 3.6 / 1000), PrintConv(|v, _| cat![v, " km/h"])]),
        tag(5, "GPSTrack", &[ValueConv(|v, _| v / 100)]),
        tag(6, "GPSDateTime", &[
            Group2("Time"),
            IsTimeStamp,
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(7, "Velocity", &[ValueConv(|_, _| {
            // (ExifTool has a mistake here: this should be the numbers divided by 100)
            warn_undefined(missing("$_"), "split");
            1.into()
        })]),
    ],
    ..TableDef::new("Garmin::GPS")
};

pub static GPS_TYPE: Names = &[(3, "Signal Lost"), (11, "Ultra Trac Trigger"), (49, "Mode Change")];

pub static GPS_EVENT: TableDef = TableDef {
    groups: ["Garmin", "GPSEvent", "Location"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "EventType", &[PrintMap(GPS_TYPE)]),
        tag(1, "Data", &[]),
        tag(100, "GPS_1", &[PrintMap(SWITCH)]),
        tag(101, "Glonass", &[PrintMap(SWITCH)]),
        tag(102, "Unknown_1", &[]),
        tag(104, "Qzss_1", &[PrintMap(SWITCH)]),
        tag(105, "Unknown_2", &[]),
        tag(106, "Galileo_1", &[PrintMap(SWITCH)]),
        tag(107, "Beidou_1", &[PrintMap(SWITCH)]),
        tag(108, "AutoSelect", &[PrintMap(SWITCH)]),
        tag(109, "Unknown_3", &[]),
        tag(110, "GPSgalileobeidou_5", &[]),
        tag(113, "Qzss_5", &[PrintMap(SWITCH)]),
    ],
    ..TableDef::new("Garmin::GPSEvent")
};

pub static GOAL_ENUM: Names = &[
    (0, "time"),
    (1, "Distance"),
    (2, "Calories"),
    (3, "Frequency"),
    (4, "Steps"),
    (5, "Ascent"),
    (6, "Active Minutes"),
];

pub static GOAL_RECURRENCE: Names = &[
    (0, "Off"),
    (1, "Daily"),
    (2, "Weekly"),
    (3, "Monthly"),
    (4, "Yearly"),
    (5, "Custom"),
];

pub static GOAL_SOURCE: Names = &[(0, "Auto"), (1, "Community"), (2, "User")];

pub static GOAL: TableDef = TableDef {
    groups: ["Garmin", "Goal", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(1, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(2, "StartDate", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "EndDate", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(4, "GoalType", &[PrintMap(GOAL_ENUM)]),
        tag(5, "Value", &[]),
        tag(6, "Repeat", &[]),
        tag(7, "TargetValue", &[]),
        tag(8, "Recurrence", &[PrintMap(GOAL_RECURRENCE)]),
        tag(9, "RecurrenceValue", &[]),
        tag(10, "Enabled", &[]),
        tag(11, "Source", &[PrintMap(GOAL_SOURCE)]),
    ],
    ..TableDef::new("Garmin::Goal")
};

pub static GOLF_COURSE: TableDef = TableDef {
    groups: ["Garmin", "GolfCourse", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "CourseID", &[]),
        tag(1, "GolfCourseName", &[]),
        tag(2, "LocalTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(3, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(4, "EndTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(8, "Out", &[]),
        tag(9, "In", &[]),
        tag(10, "Total", &[]),
        tag(11, "Tee", &[]),
        tag(12, "Slope", &[]),
        tag(21, "Rating", &[]),
    ],
    ..TableDef::new("Garmin::GolfCourse")
};

pub static GOLF_STATS: TableDef = TableDef {
    groups: ["Garmin", "GolfStats", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "GolfStatsName", &[]),
        tag(2, "Out", &[]),
        tag(3, "In", &[]),
        tag(4, "Total", &[]),
        tag(7, "FairwayHit", &[]),
        tag(8, "Gir", &[]),
        tag(9, "Putts", &[]),
    ],
    ..TableDef::new("Garmin::GolfStats")
};

pub static GYROSCOPE_DATA: TableDef = TableDef {
    groups: ["Garmin", "GyroData", "Location"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "SampleTimeOffset", &[]),
        tag(2, "GyroX", &[]),
        tag(3, "GyroY", &[]),
        tag(4, "GyroZ", &[]),
        tag(5, "CalibratedGyroX", &[]),
        tag(6, "CalibratedGyroY", &[]),
        tag(7, "CalibratedGyroZ", &[]),
    ],
    ..TableDef::new("Garmin::GyroscopeData")
};

pub static HR: TableDef = TableDef {
    groups: ["Garmin", "HR", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "FractionalTimeStamp", &[ValueConv(|v, _| v / 32768), PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "Time256", &[ValueConv(|v, _| v / 256), PrintConv(|v, _| cat![v, " s"])]),
        tag(6, "FilteredBpm", &[]),
        tag(9, "EventTimeStamp", &[]),
        tag(10, "EventTimeStamp_12", &[]),
    ],
    ..TableDef::new("Garmin::HR")
};

pub static HRM_PROFILE: TableDef = TableDef {
    groups: ["Garmin", "HRMProfile", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Enabled", &[]), tag(1, "HRMAntID", &[]), tag(2, "LogHRV", &[]), tag(3, "HRMAntIDTransType", &[])],
    ..TableDef::new("Garmin::HRMProfile")
};

pub static HRV: TableDef = TableDef {
    groups: ["Garmin", "HRV", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Time", &[])],
    ..TableDef::new("Garmin::HRV")
};

pub static HRV_STATUS: Names = &[(0, "None"), (1, "Poor"), (2, "Low"), (3, "Unbalanced"), (4, "Balanced")];

pub static HRV_STATUS_SUMMARY: TableDef = TableDef {
    groups: ["Garmin", "HRVStatusSummary", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "WeeklyAverage", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "LastNightAverage", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " ms"])]),
        tag(2, "LastNight_5MinHigh", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " ms"])]),
        tag(3, "BaselineLowUpper", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " ms"])]),
        tag(4, "BaselineBalancedLower", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " ms"])]),
        tag(5, "BaselineBalancedUpper", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " ms"])]),
        tag(6, "Status", &[PrintMap(HRV_STATUS)]),
    ],
    ..TableDef::new("Garmin::HRVStatusSummary")
};

pub static HRV_VALUE: TableDef = TableDef {
    groups: ["Garmin", "HRVValue", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Value", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " ms"])])],
    ..TableDef::new("Garmin::HRVValue")
};

pub static HR_ZONE: TableDef = TableDef {
    groups: ["Garmin", "HRZone", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(1, "HighBpm", &[PrintConv(|v, _| cat![v, " bpm"])]), tag(2, "HRZoneName", &[])],
    ..TableDef::new("Garmin::HRZone")
};

pub static HSA_ACCELEROMETER_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSAAccelData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "SamplingInterval", &[PrintConv(|v, _| cat![v, " ms"])]),
        tag(2, "AccelX", &[]),
        tag(3, "AccelY", &[]),
        tag(4, "AccelZ", &[]),
        tag(5, "TimeStamp_32k", &[]),
    ],
    ..TableDef::new("Garmin::HSAAccelerometerData")
};

pub static HSA_BODY_BATTERY_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSABodyBattery", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ProcessingInterval", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "Level", &[]),
        tag(2, "Charged", &[]),
        tag(3, "Uncharged", &[]),
    ],
    ..TableDef::new("Garmin::HSABodyBatteryData")
};

pub static HSA_CONFIGURATION_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSAConfigData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Data", &[]), tag(1, "DataSize", &[])],
    ..TableDef::new("Garmin::HSAConfigurationData")
};

pub static HSA_EVENT: TableDef = TableDef {
    groups: ["Garmin", "HSAEvent", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "EventID", &[])],
    ..TableDef::new("Garmin::HSAEvent")
};

pub static HSA_GYROSCOPE_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSAGyroData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "SamplingInterval", &[PrintConv(|v, _| cat![v, " 1/32768 s"])]),
        tag(2, "GyroX", &[]),
        tag(3, "GyroY", &[]),
        tag(4, "GyroZ", &[]),
        tag(5, "TimeStamp_32k", &[PrintConv(|v, _| cat![v, " 1/32768 s"])]),
    ],
    ..TableDef::new("Garmin::HSAGyroscopeData")
};

pub static HSA_HEART_RATE_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSA_HRData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ProcessingInterval", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "Status", &[]),
        tag(2, "HeartRate", &[]),
    ],
    ..TableDef::new("Garmin::HSAHeartRateData")
};

pub static HSA_RESPIRATION_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSARespirData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "ProcessingInterval", &[PrintConv(|v, _| cat![v, " s"])]), tag(1, "RespirationRate", &[])],
    ..TableDef::new("Garmin::HSARespirationData")
};

pub static HSA_STEP_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSAStepData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "ProcessingInterval", &[PrintConv(|v, _| cat![v, " s"])]), tag(1, "Steps", &[])],
    ..TableDef::new("Garmin::HSAStepData")
};

pub static HSA_STRESS_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSAStressData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "ProcessingInterval", &[PrintConv(|v, _| cat![v, " s"])]), tag(1, "StressLevel", &[])],
    ..TableDef::new("Garmin::HSAStressData")
};

pub static HSA_WRIST_TEMPERATURE_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSAWristTemp", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "ProcessingInterval", &[PrintConv(|v, _| cat![v, " s"])]), tag(1, "Value", &[])],
    ..TableDef::new("Garmin::HSAWristTemperatureData")
};

pub static HSA_SPO2_DATA: TableDef = TableDef {
    groups: ["Garmin", "HSA_SPO2Data", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ProcessingInterval", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "ReadingSPO2", &[]),
        tag(2, "Confidence", &[]),
    ],
    ..TableDef::new("Garmin::HSA_SPO2Data")
};

pub static HILL_SCORE_LEVEL: Names = &[
    (1, "Recreational"),
    (2, "Challenger"),
    (3, "Trained"),
    (4, "Skilled"),
    (5, "Expert"),
    (6, "Elite"),
];

pub static HILL_SCORE: TableDef = TableDef {
    groups: ["Garmin", "HillScore", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "HillScore", &[]),
        tag(1, "HillStrength", &[]),
        tag(2, "HillEndurance", &[]),
        tag(4, "Level", &[PrintMap(HILL_SCORE_LEVEL)]),
    ],
    ..TableDef::new("Garmin::HillScore")
};

pub static HOLE: TableDef = TableDef {
    groups: ["Garmin", "Hole", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "HoleNumber", &[]),
        tag(1, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(2, "Par", &[]),
        tag(3, "Handicap", &[]),
        tag(4, "PositionLat", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(5, "PositionLong", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
    ],
    ..TableDef::new("Garmin::Hole")
};

pub static JUMP: TableDef = TableDef {
    groups: ["Garmin", "Jump", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Distance", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(1, "Height", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(2, "Rotations", &[]),
        tag(3, "HangTime", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(4, "Score", &[]),
        tag(5, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(6, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(7, "GPSSpeed", &[
            Group2("Location"),
            ValueConv(|v, _| v * 3.6 / 1000),
            PrintConv(|v, _| cat![v, " km/h"]),
        ]),
        tag(8, "GPSSpeed", &[
            Group2("Location"),
            ValueConv(|v, _| v * 3.6 / 1000),
            PrintConv(|v, _| cat![v, " km/h"]),
        ]),
    ],
    ..TableDef::new("Garmin::Jump")
};

pub static INTENSITY: Names = &[
    (0, "Active"),
    (1, "Rest"),
    (2, "Warmup"),
    (3, "Cooldown"),
    (4, "Recovery"),
    (5, "Interval"),
    (6, "Other"),
];

pub static LAP_TRIGGER: Names = &[
    (0, "Manual"),
    (1, "time"),
    (2, "Distance"),
    (3, "Position Start"),
    (4, "Position Lap"),
    (5, "Position Waypoint"),
    (6, "Position Marked"),
    (7, "Session End"),
    (8, "Fitness Equipment"),
];

pub static SWIM_STROKE: Names = &[
    (0, "Freestyle"),
    (1, "Backstroke"),
    (2, "Breaststroke"),
    (3, "Butterfly"),
    (4, "Drill"),
    (5, "Mixed"),
    (6, "Im"),
    (7, "Im By Round"),
    (8, "Rimo"),
];

pub static LAP: TableDef = TableDef {
    groups: ["Garmin", "Lap", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Event", &[PrintMap(EVENT_ENUM)]),
        tag(1, "EventType", &[PrintMap(EVENT_TYPE)]),
        tag(2, "GPSDateTime", &[
            Group2("Time"),
            IsTimeStamp,
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(4, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(5, "GPSDestLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(6, "GPSDestLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(7, "TotalElapsedTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(8, "TotalTimerTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(9, "TotalDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(10, "TotalCycles", &[PrintConv(|v, _| cat![v, " cycles"])]),
        tag(11, "TotalCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(12, "TotalFatCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(13, "AvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(14, "MaxSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(15, "AvgHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(16, "MaxHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(17, "AvgCadence", &[PrintConv(|v, _| cat![v, " rpm"])]),
        tag(18, "MaxCadence", &[PrintConv(|v, _| cat![v, " rpm"])]),
        tag(19, "AvgPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(20, "MaxPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(21, "TotalAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(22, "TotalDescent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(23, "Intensity", &[PrintMap(INTENSITY)]),
        tag(24, "LapTrigger", &[PrintMap(LAP_TRIGGER)]),
        tag(25, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(26, "EventGroup", &[]),
        tag(27, "NECLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(28, "NECLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(29, "SWCLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(30, "SWCLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(32, "NumLengths", &[PrintConv(|v, _| cat![v, " lengths"])]),
        tag(33, "NormalizedPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(34, "LeftRightBalance", &[]),
        tag(35, "FirstLengthIndex", &[]),
        tag(37, "AvgStrokeDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(38, "SwimStroke", &[PrintMap(SWIM_STROKE)]),
        tag(39, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(40, "NumActiveLengths", &[PrintConv(|v, _| cat![v, " lengths"])]),
        tag(41, "TotalWork", &[PrintConv(|v, _| cat![v, " J"])]),
        tag(42, "AvgAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(43, "MaxAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(44, "GPSAccuracy", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(45, "AvgGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(46, "AvgPosGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(47, "AvgNegGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(48, "MaxPosGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(49, "MaxNegGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(50, "AvgTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(51, "MaxTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(52, "TotalMovingTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(53, "AvgPosVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(54, "AvgNegVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(55, "MaxPosVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(56, "MaxNegVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(57, "TimeInHRZone", &[]),
        tag(58, "TimeInSpeedZone", &[]),
        tag(59, "TimeInCadenceZone", &[]),
        tag(60, "TimeInPowerZone", &[]),
        tag(61, "RepetitionNum", &[]),
        tag(62, "MinAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(63, "MinHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(71, "WktStepIndex", &[]),
        tag(73, "AvgSwolf", &[]),
        tag(74, "OpponentScore", &[]),
        tag(75, "StrokeCount", &[]),
        tag(76, "ZoneCount", &[]),
        tag(77, "AvgVerticalOscillation", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(78, "AvgStanceTimePercent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(79, "AvgStanceTime", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " ms"])]),
        tag(80, "AvgFractionalCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(81, "MaxFractionalCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(82, "TotalFractionalCycles", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " cycles"])]),
        tag(83, "PlayerScore", &[]),
        tag(84, "AvgTotalHemoglobinConc", &[]),
        tag(85, "MinTotalHemoglobinConc", &[]),
        tag(86, "MaxTotalHemoglobinConc", &[]),
        tag(87, "AvgSaturatedHemoglobinPercent", &[]),
        tag(88, "MinSaturatedHemoglobinPercent", &[]),
        tag(89, "MaxSaturatedHemoglobinPercent", &[]),
        tag(91, "AvgLeftTorqueEffectiveness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(92, "AvgRightTorqueEffectiveness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(93, "AvgLeftPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(94, "AvgRightPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(95, "AvgCombinedPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(98, "TimeStanding", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(99, "StandCount", &[]),
        tag(100, "AvgLeftPco", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(101, "AvgRightPco", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(102, "AvgLeftPowerPhase", &[]),
        tag(103, "AvgLeftPowerPhasePeak", &[]),
        tag(104, "AvgRightPowerPhase", &[]),
        tag(105, "AvgRightPowerPhasePeak", &[]),
        tag(106, "AvgPowerPosition", &[]),
        tag(107, "MaxPowerPosition", &[]),
        tag(108, "AvgCadencePosition", &[]),
        tag(109, "MaxCadencePosition", &[]),
        tag(110, "EnhancedAvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(111, "EnhancedMaxSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(112, "EnhancedAvgAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(113, "EnhancedMinAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(114, "EnhancedMaxAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(115, "AvgLevMotorPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(116, "MaxLevMotorPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(117, "LevBatteryConsumption", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(118, "AvgVerticalRatio", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(119, "AvgStanceTimeBalance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(120, "AvgStepLength", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(121, "AvgVam", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(122, "AvgDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(123, "MaxDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(124, "MinTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(136, "EnhancedAvgRespirationRate", &[
            ValueConv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " Breaths/min"]),
        ]),
        tag(137, "EnhancedMaxRespirationRate", &[
            ValueConv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " Breaths/min"]),
        ]),
        tag(145, "EstSweatLoss", &[]),
        tag(147, "AvgRespirationRate", &[]),
        tag(148, "MaxRespirationRate", &[]),
        tag(149, "TotalGrit", &[PrintConv(|v, _| cat![v, " kGrit"])]),
        tag(150, "TotalFlow", &[PrintConv(|v, _| cat![v, " Flow"])]),
        tag(151, "JumpCount", &[]),
        tag(152, "ExecutionScore", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(153, "AvgGrit", &[PrintConv(|v, _| cat![v, " kGrit"])]),
        tag(154, "AvgFlow", &[PrintConv(|v, _| cat![v, " Flow"])]),
        tag(155, "RestingCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(156, "TotalFractionalAscent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(157, "TotalFractionalDescent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(158, "AvgCoreTemperature", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(159, "MinCoreTemperature", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(160, "MaxCoreTemperature", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(161, "GradeAdjustedSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(163, "Unpaved", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(164, "StepSpeedLossDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " cm/s"])]),
        tag(165, "StepSpeedLossPercentage", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(166, "AvgForce", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " N"])]),
        tag(167, "MaxForce", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " N"])]),
        tag(168, "NormalizedForce", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " N"])]),
    ],
    ..TableDef::new("Garmin::Lap")
};

pub static LENGTH_TYPE: Names = &[(0, "Idle"), (1, "Active")];

pub static LENGTH: TableDef = TableDef {
    groups: ["Garmin", "Length", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Event", &[PrintMap(EVENT_ENUM)]),
        tag(1, "EventType", &[PrintMap(EVENT_TYPE)]),
        tag(2, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "TotalElapsedTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(4, "TotalTimerTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(5, "TotalStrokes", &[PrintConv(|v, _| cat![v, " strokes"])]),
        tag(6, "AvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(7, "SwimStroke", &[PrintMap(SWIM_STROKE)]),
        tag(9, "AvgSwimmingCadence", &[PrintConv(|v, _| cat![v, " strokes/min"])]),
        tag(10, "EventGroup", &[]),
        tag(11, "TotalCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(12, "LengthType", &[PrintMap(LENGTH_TYPE)]),
        tag(18, "PlayerScore", &[]),
        tag(19, "OpponentScore", &[]),
        tag(20, "StrokeCount", &[]),
        tag(21, "ZoneCount", &[]),
        tag(22, "EnhancedAvgRespirationRate", &[
            ValueConv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " Breaths/min"]),
        ]),
        tag(23, "EnhancedMaxRespirationRate", &[
            ValueConv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " Breaths/min"]),
        ]),
        tag(24, "AvgRespirationRate", &[]),
        tag(25, "MaxRespirationRate", &[]),
    ],
    ..TableDef::new("Garmin::Length")
};

pub static MAP_SYMBOL: Names = &[
    (0, "Airport"),
    (1, "Amusement Park"),
    (2, "Anchor"),
    (3, "Ball Park"),
    (4, "Bank"),
    (5, "Bar"),
    (6, "Block Blue"),
    (7, "Boat Ramp"),
    (8, "Bowling"),
    (9, "Bridge"),
    (10, "Building"),
    (11, "Campground"),
    (12, "Car"),
    (13, "Car Rental"),
    (14, "Car Repair"),
    (15, "Cemetery"),
    (16, "Church"),
    (17, "City Large"),
    (18, "City Medium"),
    (19, "City Small"),
    (20, "Civil"),
    (21, "Controlled Area"),
    (22, "Convenience Store"),
    (23, "Crossing"),
    (24, "Dam"),
    (25, "Skull And Crossbones"),
    (26, "Danger Area"),
    (27, "Department Store"),
    (28, "Diver Down Flag 1"),
    (29, "Diver Down Flag 2"),
    (30, "Drinking Water"),
    (32, "Fast Food"),
    (33, "Fishing Area"),
    (34, "Fitness Center"),
    (35, "Forest"),
    (36, "Gas Station"),
    (37, "Glider Area"),
    (38, "Golf Course"),
    (39, "Lodging"),
    (40, "Hunting Area"),
    (41, "Information"),
    (42, "Live Theater"),
    (43, "Light"),
    (44, "Man Overboard"),
    (45, "Hospital 2"),
    (46, "Mine"),
    (47, "Movie Theater"),
    (48, "Museum"),
    (49, "Oil Field"),
    (50, "Parachute Area"),
    (51, "Park"),
    (52, "Parking 2"),
    (53, "Pharmacy"),
    (54, "Picnic Area"),
    (55, "Pizza"),
    (56, "Post Office"),
    (57, "Rv Park"),
    (58, "Residence"),
    (59, "Restricted Area"),
    (60, "Restaurant"),
    (61, "Restroom"),
    (62, "Scales"),
    (63, "Scenic Area"),
    (64, "School"),
    (65, "Shipwreck"),
    (66, "Shopping Center"),
    (67, "Short Tower"),
    (68, "Shower"),
    (69, "Skiing Area"),
    (70, "Stadium"),
    (71, "Summit"),
    (72, "Swimming Area"),
    (73, "Tall Tower"),
    (74, "Telephone"),
    (75, "Toll Booth"),
    (76, "Trail Head"),
    (77, "Truck Stop"),
    (78, "Tunnel"),
    (79, "Ultralight Area"),
    (80, "Zoo"),
    (81, "Geocache"),
    (82, "Geocache Found"),
    (83, "Flag Blue"),
    (84, "Pin Blue"),
    (85, "Bike Trail"),
    (86, "Ice Skating"),
    (88, "Beacon"),
    (89, "Horn"),
    (90, "Beach"),
    (91, "Buoy White"),
    (92, "Wrecker"),
    (93, "Navaid Amber"),
    (94, "Navaid Black"),
    (95, "Navaid Blue"),
    (96, "Navaid Green White"),
    (97, "Navaid Green"),
    (98, "Navaid Green Red"),
    (99, "Navaid Orange"),
    (100, "Navaid Red Green"),
    (101, "Navaid Red White"),
    (102, "Navaid Red"),
    (103, "Navaid Violet"),
    (104, "Navaid White"),
    (105, "Navaid White Green"),
    (106, "Navaid White Red"),
    (108, "Bell"),
    (109, "Block Green"),
    (110, "Block Red"),
    (111, "Food Source"),
    (116, "Flag Green"),
    (117, "Flag Red"),
    (118, "Pin Green"),
    (119, "Pin Red"),
    (120, "Atv"),
    (121, "Big Game"),
    (122, "Blind"),
    (123, "Blood Trail"),
    (124, "Cover"),
    (125, "Covey"),
    (127, "Furbearer"),
    (128, "Lodge"),
    (129, "Small Game"),
    (130, "Animal Tracks"),
    (131, "Treed Quarry"),
    (132, "Tree Stand"),
    (133, "Truck"),
    (134, "Upland Game"),
    (135, "Waterfowl"),
    (136, "Water Source"),
];

pub static LOCATION: TableDef = TableDef {
    groups: ["Garmin", "Location", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "LocationName", &[]),
        tag(1, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(2, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(3, "LocationSymbol", &[PrintMap(MAP_SYMBOL)]),
        tag(4, "GPSAltitude", &[Group2("Location"), ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(5, "EnhancedAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(6, "LocationDescription", &[]),
    ],
    ..TableDef::new("Garmin::Location")
};

pub static MAGNETOMETER_DATA: TableDef = TableDef {
    groups: ["Garmin", "MagData", "Location"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "SampleTimeOffset", &[]),
        tag(2, "MagX", &[]),
        tag(3, "MagY", &[]),
        tag(4, "MagZ", &[]),
        tag(5, "CalibratedMagX", &[]),
        tag(6, "CalibratedMagY", &[]),
        tag(7, "CalibratedMagZ", &[]),
    ],
    ..TableDef::new("Garmin::MagnetometerData")
};

pub static RELIEF_SHADING: Names = &[(0, "Default"), (1, "Off"), (2, "On")];

pub static ORIENTATION: Names = &[(0, "North Up"), (1, "Track Up")];

pub static VISIBILITY_STATUS: Names = &[(0, "Hide"), (1, "Show")];

pub static GUIDE_TEXT: Names = &[(0, "Never Display"), (1, "Always Display"), (2, "When Navigating")];

pub static COURSES: Names = &[(0, "Follow Course"), (1, "Use Map")];

pub static LIGHT_SECTORS_STATUS: Names = &[(0, "Off"), (1, "On"), (2, "Auto")];

pub static MAP_LAYER: TableDef = TableDef {
    groups: ["Garmin", "MapLayer", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(2, "ReliefShading", &[PrintMap(RELIEF_SHADING)]),
        tag(11, "Orientation", &[PrintMap(ORIENTATION)]),
        tag(13, "UserLocations", &[PrintMap(VISIBILITY_STATUS)]),
        tag(14, "AutoZoom", &[PrintMap(SWITCH)]),
        tag(15, "GuideText", &[PrintMap(GUIDE_TEXT)]),
        tag(16, "TrackLog", &[PrintMap(VISIBILITY_STATUS)]),
        tag(20, "Courses", &[PrintMap(COURSES)]),
        tag(23, "SpotSoundings", &[PrintMap(SWITCH)]),
        tag(24, "LightSectors", &[PrintMap(LIGHT_SECTORS_STATUS)]),
        tag(27, "Segments", &[PrintMap(VISIBILITY_STATUS)]),
        tag(28, "Contours", &[PrintMap(VISIBILITY_STATUS)]),
        tag(29, "SomeLabel", &[]),
        tag(31, "Popularity", &[PrintMap(SWITCH)]),
    ],
    ..TableDef::new("Garmin::MapLayer")
};

pub static MAX_MET_CATEGORY: Names = &[(0, "Generic"), (1, "Cycling")];

pub static MAX_MET_HEART_RATE_SOURCE: Names = &[(0, "Whr"), (1, "HRM")];

pub static MAX_MET_SPEED_SOURCE: Names = &[(0, "Onboard GPS"), (1, "Connected GPS"), (2, "Cadence")];

pub static MAX_MET_DATA: TableDef = TableDef {
    groups: ["Garmin", "MaxMetData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "UpdateTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(2, "VO2Max", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mL/kg/min"])]),
        tag(5, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(6, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(8, "MaxMetCategory", &[PrintMap(MAX_MET_CATEGORY)]),
        tag(9, "CalibratedData", &[]),
        tag(12, "HRSource", &[PrintMap(MAX_MET_HEART_RATE_SOURCE)]),
        tag(13, "SpeedSource", &[PrintMap(MAX_MET_SPEED_SOURCE)]),
    ],
    ..TableDef::new("Garmin::MaxMetData")
};

pub static MEMO_GLOB: TableDef = TableDef {
    groups: ["Garmin", "MemoGlob", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Memo", &[]),
        tag(1, "MesgNum", &[PrintMap(MESG_NUM)]),
        tag(2, "ParentIndex", &[]),
        tag(3, "FieldNum", &[]),
        tag(4, "Data", &[]),
    ],
    ..TableDef::new("Garmin::MemoGlob")
};

pub static MESG_COUNT: Names = &[(0, "Num Per File"), (1, "Max Per File"), (2, "Max Per File Type")];

pub static MESG_CAPABILITIES: TableDef = TableDef {
    groups: ["Garmin", "MesgCaps", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "File", &[PrintMap(FILE)]),
        tag(1, "MesgNum", &[PrintMap(MESG_NUM)]),
        tag(2, "CountType", &[PrintMap(MESG_COUNT)]),
        tag(3, "Count", &[]),
    ],
    ..TableDef::new("Garmin::MesgCapabilities")
};

pub static MET_ZONE: TableDef = TableDef {
    groups: ["Garmin", "MetZone", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "HighBpm", &[]),
        tag(2, "Calories", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " kcal / min"])]),
        tag(3, "FatCalories", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " kcal / min"])]),
    ],
    ..TableDef::new("Garmin::MetZone")
};

pub static METRONOME: TableDef = TableDef {
    groups: ["Garmin", "Metronome", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Enabled", &[PrintMap(SWITCH)]),
        tag(1, "BeatsPerMinute", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(2, "AlertFrequency", &[]),
        tag(3, "SoundAndVibe", &[PrintMap(SOUND_AND_VIBE)]),
    ],
    ..TableDef::new("Garmin::Metronome")
};

pub static ACTIVITY_SUBTYPE: Names = &[
    (0, "Generic"),
    (1, "Treadmill"),
    (2, "Street"),
    (3, "Trail"),
    (4, "Track"),
    (5, "Spin"),
    (6, "Indoor Cycling"),
    (7, "Road"),
    (8, "Mountain"),
    (9, "Downhill"),
    (10, "Recumbent"),
    (11, "Cyclocross"),
    (12, "Hand Cycling"),
    (13, "Track Cycling"),
    (14, "Indoor Rowing"),
    (15, "Elliptical"),
    (16, "Stair Climbing"),
    (17, "Lap Swimming"),
    (18, "Open Water"),
    (254, "All"),
];

pub static ACTIVITY_LEVEL: Names = &[(0, "Low"), (1, "Medium"), (2, "High")];

pub static MONITORING: TableDef = TableDef {
    groups: ["Garmin", "Monitoring", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "DeviceIndex", &[]),
        tag(1, "Calories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(2, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(3, "Cycles", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " cycles"])]),
        tag(4, "ActiveTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(5, "ActivityType", &[PrintMap(ACTIVITY_TYPE)]),
        tag(6, "ActivitySubtype", &[PrintMap(ACTIVITY_SUBTYPE)]),
        tag(7, "ActivityLevel", &[PrintMap(ACTIVITY_LEVEL)]),
        tag(8, "Distance_16", &[PrintConv(|v, _| cat![v, " 100 * m"])]),
        tag(9, "Cycles_16", &[PrintConv(|v, _| cat![v, " 2 * cycles (steps)"])]),
        tag(10, "ActiveTime_16", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(11, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(12, "Temperature", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(14, "TemperatureMin", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(15, "TemperatureMax", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(16, "ActivityTime", &[]),
        tag(19, "ActiveCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(24, "CurrentActivityTypeIntensity", &[]),
        tag(25, "TimeStampMin_8", &[PrintConv(|v, _| cat![v, " min"])]),
        tag(26, "TimeStamp_16", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(27, "HeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(28, "Intensity", &[ValueConv(|v, _| v / 10)]),
        tag(29, "DurationMin", &[PrintConv(|v, _| cat![v, " min"])]),
        tag(30, "Duration", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(31, "Ascent", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(32, "Descent", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(33, "ModerateActivityMinutes", &[PrintConv(|v, _| cat![v, " minutes"])]),
        tag(34, "VigorousActivityMinutes", &[PrintConv(|v, _| cat![v, " minutes"])]),
    ],
    ..TableDef::new("Garmin::Monitoring")
};

pub static MONITORING_HR_DATA: TableDef = TableDef {
    groups: ["Garmin", "MonitorHRData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "RestingHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(1, "CurrentDayRestingHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
    ],
    ..TableDef::new("Garmin::MonitoringHRData")
};

pub static MONITORING_INFO: TableDef = TableDef {
    groups: ["Garmin", "MonitorInfo", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(1, "ActivityType", &[]),
        tag(3, "CyclesToDistance", &[]),
        tag(4, "CyclesToCalories", &[]),
        tag(5, "RestingMetabolicRate", &[PrintConv(|v, _| cat![v, " kcal / day"])]),
    ],
    ..TableDef::new("Garmin::MonitoringInfo")
};

pub static MTB_CX: TableDef = TableDef {
    groups: ["Garmin", "MtbCx", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(1, "GritFlowJumpRecording", &[PrintMap(SWITCH)]), tag(2, "JumpAlerts", &[PrintMap(SWITCH)])],
    ..TableDef::new("Garmin::MtbCx")
};

pub static MULTISPORT_ACTIVITY: TableDef = TableDef {
    groups: ["Garmin", "MultisportActivity", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(1, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(2, "LockDevice", &[PrintMap(SWITCH)]),
        tag(3, "MultisportActivityName", &[]),
    ],
    ..TableDef::new("Garmin::MultisportActivity")
};

pub static ALLOW: Names = &[(0, "Do Not Allow"), (1, "Allow")];

pub static POWER_SAVE_TIMEOUT: Names = &[(0, "Normal"), (1, "Extended")];

pub static SPORT_CHANGE: Names = &[(0, "Manual Only"), (1, "On")];

pub static MULTISPORT_SETTINGS: TableDef = TableDef {
    groups: ["Garmin", "MultisportSettings", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "MultisportSettingsName", &[]),
        tag(1, "Transitions", &[PrintMap(SWITCH)]),
        tag(2, "NumberOfActivities", &[]),
        tag(3, "AutoPause", &[PrintMap(ALLOW)]),
        tag(4, "Alerts", &[PrintMap(ALLOW)]),
        tag(5, "AutoLap", &[PrintMap(ALLOW)]),
        tag(6, "PowerSaveTimeout", &[PrintMap(POWER_SAVE_TIMEOUT)]),
        tag(7, "AutoScroll", &[PrintMap(ALLOW)]),
        tag(8, "Repeat", &[PrintMap(SWITCH)]),
        tag(10, "SportChange", &[PrintMap(SPORT_CHANGE)]),
    ],
    ..TableDef::new("Garmin::MultisportSettings")
};

pub static MUSIC_INFO: TableDef = TableDef {
    groups: ["Garmin", "MusicInfo", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(2, "Title", &[]),
        tag(3, "Artist", &[]),
        tag(4, "Genre", &[]),
        tag(5, "Duration", &[PrintConv(|v, _| cat![v, " s"])]),
    ],
    ..TableDef::new("Garmin::MusicInfo")
};

pub static NMEA_SENTENCE: TableDef = TableDef {
    groups: ["Garmin", "NMEA", "Location"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]), tag(1, "Sentence", &[])],
    ..TableDef::new("Garmin::NMEASentence")
};

pub static NAP_PERIOD_FEEDBACK: Names = &[
    (0, "None"),
    (1, "Multiple Naps During Day"),
    (2, "Jetlag Ideal Timing Ideal Duration"),
    (3, "Jetlag Ideal Timing Long Duration"),
    (4, "Jetlag Late Timing Ideal Duration"),
    (5, "Jetlag Late Timing Long Duration"),
    (6, "Ideal Timing Ideal Duration Low Need"),
    (7, "Ideal Timing Ideal Duration High Need"),
    (8, "Ideal Timing Long Duration Low Need"),
    (9, "Ideal Timing Long Duration High Need"),
    (10, "Late Timing Ideal Duration Low Need"),
    (11, "Late Timing Ideal Duration High Need"),
    (12, "Late Timing Long Duration Low Need"),
    (13, "Late Timing Long Duration High Need"),
    (14, "Ideal Duration Low Need"),
    (15, "Ideal Duration High Need"),
    (16, "Long Duration Low Need"),
    (17, "Long Duration High Need"),
];

pub static NAP_SOURCE: Names = &[(0, "Automatic"), (1, "Manual Device"), (2, "Manual Gc")];

pub static NAP_EVENT: TableDef = TableDef {
    groups: ["Garmin", "NapEvent", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(1, "StartTimezoneOffset", &[PrintConv(|v, _| cat![v, " minutes"])]),
        tag(2, "EndTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "EndTimezoneOffset", &[PrintConv(|v, _| cat![v, " minutes"])]),
        tag(4, "Feedback", &[PrintMap(NAP_PERIOD_FEEDBACK)]),
        tag(5, "IsDeleted", &[]),
        tag(6, "Source", &[PrintMap(NAP_SOURCE)]),
        tag(7, "UpdateTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Garmin::NapEvent")
};

pub static OBDII_DATA: TableDef = TableDef {
    groups: ["Garmin", "OBDIIData", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "TimeOffset", &[]),
        tag(2, "Pid", &[]),
        tag(3, "RawData", &[]),
        tag(4, "PidDataSize", &[]),
        tag(5, "SystemTime", &[]),
        tag(6, "StartTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(7, "StartTimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
    ],
    ..TableDef::new("Garmin::OBDIIData")
};

pub static OHR_SETTINGS: TableDef = TableDef {
    groups: ["Garmin", "OHRSettings", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Enabled", &[PrintMap(SWITCH)])],
    ..TableDef::new("Garmin::OHRSettings")
};

pub static SENSOR_TYPE: Names = &[(0, "Accelerometer"), (1, "Gyroscope"), (2, "Compass"), (3, "Barometer")];

pub static ONE_D_SENSOR_CALIBRATION: TableDef = TableDef {
    groups: ["Garmin", "OneDSensorCal", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "SensorType", &[PrintMap(SENSOR_TYPE)]),
        tag(1, "CalibrationFactor", &[]),
        tag(2, "CalibrationDivisor", &[PrintConv(|v, _| cat![v, " counts"])]),
        tag(3, "LevelShift", &[]),
        tag(4, "OffsetCal", &[]),
    ],
    ..TableDef::new("Garmin::OneDSensorCalibration")
};

pub static OPEN_WATER_EVENT_TYPE: Names = &[(44, "Change Stroke")];

pub static OPEN_WATER_EVENT: TableDef = TableDef {
    groups: ["Garmin", "OpenWaterEvent", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "EventType", &[PrintMap(OPEN_WATER_EVENT_TYPE)]), tag(5, "SwimStroke", &[PrintMap(SWIM_STROKE)])],
    ..TableDef::new("Garmin::OpenWaterEvent")
};

pub static RECORD_METRIC: Names = &[(0, "time"), (1, "Distance"), (2, "Ascent"), (3, "Power")];

pub static PERSONAL_RECORD: TableDef = TableDef {
    groups: ["Garmin", "PersonalRecord", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Metric", &[PrintMap(RECORD_METRIC)]),
        tag(1, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(2, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(5, "Record", &[]),
    ],
    ..TableDef::new("Garmin::PersonalRecord")
};

pub static POWER_MODE: TableDef = TableDef {
    groups: ["Garmin", "PowerMode", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "LowBatteryAlert", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "DefaultMode", &[]),
        tag(3, "AutoEnableTime", &[PrintConv(|v, _| cat![v, " s"])]),
    ],
    ..TableDef::new("Garmin::PowerMode")
};

pub static POWER_ZONE: TableDef = TableDef {
    groups: ["Garmin", "PowerZone", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(1, "HighValue", &[PrintConv(|v, _| cat![v, " watts"])]), tag(2, "PowerZoneName", &[])],
    ..TableDef::new("Garmin::PowerZone")
};

pub static RACE: TableDef = TableDef {
    groups: ["Garmin", "Race", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(3, "GoalTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(4, "GoalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(5, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(7, "SplitDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
    ],
    ..TableDef::new("Garmin::Race")
};

pub static RACE_EVENT: TableDef = TableDef {
    groups: ["Garmin", "RaceEvent", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "EventID", &[]),
        tag(2, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(4, "RaceEventName", &[]),
        tag(5, "Location", &[]),
        tag(6, "StartPointLat", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(7, "StartPointLong", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(10, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(12, "TargetTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(24, "City", &[]),
        tag(26, "Country", &[]),
    ],
    ..TableDef::new("Garmin::RaceEvent")
};

pub static ZONE_METRIC: Names = &[(0, "Heart Rate"), (1, "Speed"), (2, "Cadence"), (3, "Power"), (4, "Elevation")];

pub static ALERT_ZONE: Names = &[
    (0, "Off"),
    (1, "Custom"),
    (101, "Zone 1"),
    (102, "Zone 2"),
    (103, "Zone 3"),
    (104, "Zone 4"),
    (105, "Zone 5"),
];

pub static RANGE_ALERT: TableDef = TableDef {
    groups: ["Garmin", "RangeAlert", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "Metric", &[PrintMap(ZONE_METRIC)]),
        tag(2, "LowStatus", &[PrintMap(ALERT_ZONE)]),
        tag(3, "LowValue", &[]),
        tag(4, "HighStatus", &[PrintMap(ALERT_ZONE)]),
        tag(5, "HighValue", &[]),
    ],
    ..TableDef::new("Garmin::RangeAlert")
};

pub static RAW_BBI: TableDef = TableDef {
    groups: ["Garmin", "RawBBI", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(1, "Data", &[]),
        tag(2, "Time", &[]),
        tag(3, "Quality", &[]),
        tag(4, "Gap", &[]),
    ],
    ..TableDef::new("Garmin::RawBBI")
};

pub static STROKE_TYPE: Names = &[
    (0, "No Event"),
    (1, "Other"),
    (2, "Serve"),
    (3, "Forehand"),
    (4, "Backhand"),
    (5, "Smash"),
];

pub static RECORD: TableDef = TableDef {
    groups: ["Garmin", "Record", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(1, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(2, "GPSAltitude", &[Group2("Location"), ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(3, "HeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(4, "Cadence", &[PrintConv(|v, _| cat![v, " rpm"])]),
        tag(5, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(6, "GPSSpeed", &[
            Group2("Location"),
            ValueConv(|v, _| v * 3.6 / 1000),
            PrintConv(|v, _| cat![v, " km/h"]),
        ]),
        tag(7, "Power", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(8, "CompressedSpeedDistance", &[]),
        tag(9, "Grade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(10, "Resistance", &[]),
        tag(11, "TimeFromCourse", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(12, "CycleLength", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(13, "Temperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(17, "Speed_1s", &[]),
        tag(18, "Cycles", &[PrintConv(|v, _| cat![v, " cycles"])]),
        tag(19, "TotalCycles", &[PrintConv(|v, _| cat![v, " cycles"])]),
        tag(28, "CompressedAccumulatedPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(29, "AccumulatedPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(30, "LeftRightBalance", &[]),
        tag(31, "GPSAccuracy", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(32, "VerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(33, "Calories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(39, "VerticalOscillation", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(40, "StanceTimePercent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(41, "StanceTime", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " ms"])]),
        tag(42, "ActivityType", &[PrintMap(ACTIVITY_TYPE)]),
        tag(43, "LeftTorqueEffectiveness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(44, "RightTorqueEffectiveness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(45, "LeftPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(46, "RightPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(47, "CombinedPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(48, "Time128", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " s"])]),
        tag(49, "StrokeType", &[PrintMap(STROKE_TYPE)]),
        tag(50, "Zone", &[]),
        tag(51, "BallSpeed", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(52, "Cadence256", &[ValueConv(|v, _| v / 256), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(53, "FractionalCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(54, "TotalHemoglobinConc", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " g/dL"])]),
        tag(55, "TotalHemoglobinConcMin", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " g/dL"])]),
        tag(56, "TotalHemoglobinConcMax", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " g/dL"])]),
        tag(57, "SaturatedHemoglobinPercent", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " %"])]),
        tag(58, "SaturatedHemoglobinPercentMin", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " %"])]),
        tag(59, "SaturatedHemoglobinPercentMax", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " %"])]),
        tag(62, "DeviceIndex", &[]),
        tag(67, "LeftPco", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(68, "RightPco", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(69, "LeftPowerPhase", &[]),
        tag(70, "LeftPowerPhasePeak", &[]),
        tag(71, "RightPowerPhase", &[]),
        tag(72, "RightPowerPhasePeak", &[]),
        tag(73, "GPSSpeed", &[
            Group2("Location"),
            ValueConv(|v, _| v * 3.6 / 1000),
            PrintConv(|v, _| cat![v, " km/h"]),
        ]),
        tag(78, "GPSAltitude", &[Group2("Location"), ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(81, "BatterySoc", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(82, "MotorPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(83, "VerticalRatio", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(84, "StanceTimeBalance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(85, "StepLength", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(87, "CycleLength16", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(90, "PerformanceCondition", &[]),
        tag(91, "AbsolutePressure", &[PrintConv(|v, _| cat![v, " Pa"])]),
        tag(92, "Depth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(93, "NextStopDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(94, "NextStopTime", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(95, "TimeToSurface", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(96, "NdlTime", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(97, "CnsLoad", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(98, "N2Load", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(99, "RespirationRate", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(108, "EnhancedRespirationRate", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " Breaths/min"])]),
        tag(114, "Grit", &[]),
        tag(115, "Flow", &[]),
        tag(116, "CurrentStress", &[ValueConv(|v, _| v / 100)]),
        tag(117, "EbikeTravelRange", &[PrintConv(|v, _| cat![v, " km"])]),
        tag(118, "EbikeBatteryLevel", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(119, "EbikeAssistMode", &[PrintConv(|v, _| cat![v, " depends on sensor"])]),
        tag(120, "EbikeAssistLevelPercent", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(121, "TotalAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(123, "AirTimeRemaining", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(124, "PressureSac", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " bar/min"])]),
        tag(125, "VolumeSac", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " L/min"])]),
        tag(126, "Rmv", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " L/min"])]),
        tag(127, "AscentRate", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(129, "PO2", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(136, "WristHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(137, "StaminaPotential", &[]),
        tag(138, "Stamina", &[]),
        tag(139, "CoreTemperature", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(140, "GradeAdjustedSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(143, "BodyBattery", &[]),
        tag(144, "ExternalHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(146, "StepSpeedLossDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " cm/s"])]),
        tag(147, "StepSpeedLossPercentage", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(148, "Force", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " N"])]),
    ],
    ..TableDef::new("Garmin::Record")
};

pub static RESPIRATION_RATE: TableDef = TableDef {
    groups: ["Garmin", "RespirationRate", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "RespirationRate", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " breaths/min"])])],
    ..TableDef::new("Garmin::RespirationRate")
};

pub static ROUTING_MODE: Names = &[
    (0, "Automobile Driving"),
    (1, "Road Cycling"),
    (2, "Pedestrian"),
    (4, "Mountain Biking"),
    (5, "Straight Line"),
    (6, "Motorcycle Driving"),
    (11, "Gravel Cycling"),
    (12, "Mixed Surface Cycling"),
];

pub static CALCULATION_METHOD: Names = &[(0, "Minimize Time"), (1, "Minimize Distance"), (3, "Minimize Ascent")];

pub static AVOIDANCES: Names = &[
    (0, "U Turns"),
    (1, "Toll Roads"),
    (2, "Major Highways"),
    (3, "Unpaved Roads"),
    (4, "Carpool Lanes"),
    (5, "Interstate Hwy"),
    (6, "Ferries"),
    (7, "Narrow Trails"),
    (8, "Climbing Paths"),
];

pub static ROUTE_RECALCULATION: Names = &[(0, "Automatic"), (1, "Off"), (2, "Prompted")];

pub static ROUTING_TYPE: Names = &[(0, "Bearing"), (1, "Course")];

pub static COURSE_RECALCULATION: Names = &[
    (0, "Auto Pause"),
    (1, "Auto Reroute"),
    (2, "Prompt Only"),
    (3, "Prompt With Auto Reroute"),
];

pub static ROUTING: TableDef = TableDef {
    groups: ["Garmin", "Routing", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "RoutingMode", &[PrintMap(ROUTING_MODE)]),
        tag(1, "CalculationMethod", &[PrintMap(CALCULATION_METHOD)]),
        tag(2, "LockOnRoad", &[PrintMap(SWITCH)]),
        tag(3, "Avoidances", &[PrintBits(AVOIDANCES)]),
        tag(4, "RouteRecalculation", &[PrintMap(ROUTE_RECALCULATION)]),
        tag(5, "RoutingType", &[PrintMap(ROUTING_TYPE)]),
        tag(7, "CourseRecalculation", &[PrintMap(COURSE_RECALCULATION)]),
    ],
    ..TableDef::new("Garmin::Routing")
};

pub static SDM_PROFILE: TableDef = TableDef {
    groups: ["Garmin", "SDMProfile", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Enabled", &[]),
        tag(1, "SDMAntID", &[]),
        tag(2, "SDMCalFactor", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " %"])]),
        tag(3, "Odometer", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "SpeedSource", &[]),
        tag(5, "SDMAntIDTransType", &[]),
        tag(7, "OdometerRollover", &[]),
    ],
    ..TableDef::new("Garmin::SDMProfile")
};

pub static SPO2_MEASUREMENT_TYPE: Names = &[
    (0, "Off Wrist"),
    (1, "Spot Check"),
    (2, "Continuous Check"),
    (3, "Periodic"),
];

pub static SPO2_DATA: TableDef = TableDef {
    groups: ["Garmin", "SPO2Data", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ReadingSPO2", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(1, "ReadingConfidence", &[ValueConv(|v, _| v / 1)]),
        tag(2, "Mode", &[PrintMap(SPO2_MEASUREMENT_TYPE)]),
    ],
    ..TableDef::new("Garmin::SPO2Data")
};

pub static SCHEDULE_ENUM: Names = &[(0, "Workout"), (1, "Course")];

pub static SCHEDULE: TableDef = TableDef {
    groups: ["Garmin", "Schedule", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Manufacturer", &[PrintMap(MANUFACTURER)]),
        tag(1, "Product", &[]),
        tag(2, "SerialNumber", &[]),
        tag(3, "TimeCreated", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(4, "Completed", &[]),
        tag(5, "ScheduleType", &[PrintMap(SCHEDULE_ENUM)]),
        tag(6, "ScheduledTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Garmin::Schedule")
};

pub static FAIRWAY: Names = &[(0, "Left"), (1, "Right"), (2, "Hit")];

pub static SCORE: TableDef = TableDef {
    groups: ["Garmin", "Score", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "HoleNumber", &[]),
        tag(2, "Score", &[]),
        tag(5, "Putts", &[]),
        tag(6, "Fairway", &[PrintMap(FAIRWAY)]),
    ],
    ..TableDef::new("Garmin::Score")
};

pub static SEGMENT_FILE: TableDef = TableDef {
    groups: ["Garmin", "SegFile", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "FileUUID", &[]),
        tag(3, "Enabled", &[]),
        tag(4, "UserProfilePrimaryKey", &[]),
        tag(7, "LeaderType", &[]),
        tag(8, "LeaderGroupPrimaryKey", &[]),
        tag(9, "LeaderActivityID", &[]),
        tag(10, "LeaderActivityIDString", &[]),
        tag(11, "DefaultRaceLeader", &[]),
    ],
    ..TableDef::new("Garmin::SegmentFile")
};

pub static SEGMENT_DELETE_STATUS: Names = &[(0, "Do Not Delete"), (1, "Delete One"), (2, "Delete All")];

pub static SEGMENT_SELECTION_TYPE: Names = &[(0, "Starred"), (1, "Suggested")];

pub static SEGMENT_ID: TableDef = TableDef {
    groups: ["Garmin", "SegmentID", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "SegmentIDName", &[]),
        tag(1, "UUID", &[]),
        tag(2, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(3, "Enabled", &[]),
        tag(4, "UserProfilePrimaryKey", &[]),
        tag(5, "DeviceID", &[]),
        tag(6, "DefaultRaceLeader", &[]),
        tag(7, "DeleteStatus", &[PrintMap(SEGMENT_DELETE_STATUS)]),
        tag(8, "SelectionType", &[PrintMap(SEGMENT_SELECTION_TYPE)]),
    ],
    ..TableDef::new("Garmin::SegmentID")
};

pub static SPORT_EVENT: Names = &[
    (0, "Uncategorized"),
    (1, "Geocaching"),
    (2, "Fitness"),
    (3, "Recreation"),
    (4, "Race"),
    (5, "Special Event"),
    (6, "Training"),
    (7, "Transportation"),
    (8, "Touring"),
];

pub static SEGMENT_LAP_STATUS: Names = &[(0, "End"), (1, "Fail")];

pub static SEGMENT_LAP: TableDef = TableDef {
    groups: ["Garmin", "SegLap", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Event", &[PrintMap(EVENT_ENUM)]),
        tag(1, "EventType", &[PrintMap(EVENT_TYPE)]),
        tag(2, "GPSDateTime", &[
            Group2("Time"),
            IsTimeStamp,
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(4, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(5, "GPSDestLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(6, "GPSDestLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(7, "TotalElapsedTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(8, "TotalTimerTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(9, "TotalDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(10, "TotalCycles", &[PrintConv(|v, _| cat![v, " cycles"])]),
        tag(11, "TotalCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(12, "TotalFatCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(13, "AvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(14, "MaxSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(15, "AvgHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(16, "MaxHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(17, "AvgCadence", &[PrintConv(|v, _| cat![v, " rpm"])]),
        tag(18, "MaxCadence", &[PrintConv(|v, _| cat![v, " rpm"])]),
        tag(19, "AvgPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(20, "MaxPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(21, "TotalAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(22, "TotalDescent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(23, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(24, "EventGroup", &[]),
        tag(25, "NECLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(26, "NECLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(27, "SWCLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(28, "SWCLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(29, "SegmentLapName", &[]),
        tag(30, "NormalizedPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(31, "LeftRightBalance", &[]),
        tag(32, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(33, "TotalWork", &[PrintConv(|v, _| cat![v, " J"])]),
        tag(34, "AvgAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(35, "MaxAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(36, "GPSAccuracy", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(37, "AvgGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(38, "AvgPosGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(39, "AvgNegGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(40, "MaxPosGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(41, "MaxNegGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(42, "AvgTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(43, "MaxTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(44, "TotalMovingTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(45, "AvgPosVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(46, "AvgNegVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(47, "MaxPosVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(48, "MaxNegVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(49, "TimeInHRZone", &[]),
        tag(50, "TimeInSpeedZone", &[]),
        tag(51, "TimeInCadenceZone", &[]),
        tag(52, "TimeInPowerZone", &[]),
        tag(53, "RepetitionNum", &[]),
        tag(54, "MinAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(55, "MinHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(56, "ActiveTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(57, "WktStepIndex", &[]),
        tag(58, "SportEvent", &[PrintMap(SPORT_EVENT)]),
        tag(59, "AvgLeftTorqueEffectiveness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(60, "AvgRightTorqueEffectiveness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(61, "AvgLeftPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(62, "AvgRightPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(63, "AvgCombinedPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(64, "Status", &[PrintMap(SEGMENT_LAP_STATUS)]),
        tag(65, "UUID", &[]),
        tag(66, "AvgFractionalCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(67, "MaxFractionalCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(68, "TotalFractionalCycles", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " cycles"])]),
        tag(69, "FrontGearShiftCount", &[]),
        tag(70, "RearGearShiftCount", &[]),
        tag(71, "TimeStanding", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(72, "StandCount", &[]),
        tag(73, "AvgLeftPco", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(74, "AvgRightPco", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(75, "AvgLeftPowerPhase", &[]),
        tag(76, "AvgLeftPowerPhasePeak", &[]),
        tag(77, "AvgRightPowerPhase", &[]),
        tag(78, "AvgRightPowerPhasePeak", &[]),
        tag(79, "AvgPowerPosition", &[]),
        tag(80, "MaxPowerPosition", &[]),
        tag(81, "AvgCadencePosition", &[]),
        tag(82, "MaxCadencePosition", &[]),
        tag(83, "Manufacturer", &[PrintMap(MANUFACTURER)]),
        tag(84, "TotalGrit", &[PrintConv(|v, _| cat![v, " kGrit"])]),
        tag(85, "TotalFlow", &[PrintConv(|v, _| cat![v, " Flow"])]),
        tag(86, "AvgGrit", &[PrintConv(|v, _| cat![v, " kGrit"])]),
        tag(87, "AvgFlow", &[PrintConv(|v, _| cat![v, " Flow"])]),
        tag(89, "TotalFractionalAscent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(90, "TotalFractionalDescent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(91, "EnhancedAvgAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(92, "EnhancedMaxAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(93, "EnhancedMinAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
    ],
    ..TableDef::new("Garmin::SegmentLap")
};

pub static SEGMENT_LEADERBOARD_TYPE: Names = &[
    (0, "Overall"),
    (1, "Personal Best"),
    (2, "Connections"),
    (3, "Group"),
    (4, "Challenger"),
    (5, "Kom"),
    (6, "Qom"),
    (7, "Pr"),
    (8, "Goal"),
    (9, "Carrot"),
    (10, "Club Leader"),
    (11, "Rival"),
    (12, "Last"),
    (13, "Recent Best"),
    (14, "Course Record"),
];

pub static SEGMENT_LEADERBOARD_ENTRY: TableDef = TableDef {
    groups: ["Garmin", "SegLeaderboard", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "SegmentLeaderboardName", &[]),
        tag(1, "SegLeaderboardType", &[PrintMap(SEGMENT_LEADERBOARD_TYPE)]),
        tag(2, "GroupPrimaryKey", &[]),
        tag(3, "ActivityID", &[]),
        tag(4, "SegmentTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(5, "ActivityIDString", &[]),
    ],
    ..TableDef::new("Garmin::SegmentLeaderboardEntry")
};

pub static SEGMENT_POINT: TableDef = TableDef {
    groups: ["Garmin", "SegPoint", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(2, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(3, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "GPSAltitude", &[Group2("Location"), ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(5, "LeaderTime", &[]),
        tag(6, "GPSAltitude", &[Group2("Location"), ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
    ],
    ..TableDef::new("Garmin::SegmentPoint")
};

pub static USE_STATUS: Names = &[(0, "Off"), (1, "Indoor"), (2, "Always")];

pub static CONNECTION_TYPE: Names = &[(0, "Antplus"), (1, "Bluetooth Low Energy"), (2, "Bluetooth")];

pub static SENSOR_DEVICE_TYPE: Names = &[
    (0, "External Heart Rate"),
    (1, "Cadence"),
    (2, "Foot Pod"),
    (3, "Power"),
    (4, "Speed"),
    (5, "Speed Cadence"),
    (6, "Tempe"),
    (8, "Shimano Di2"),
    (10, "Edge Remote"),
    (12, "Smart Trainer"),
    (13, "Lights"),
    (14, "Radar"),
    (15, "Extended Display"),
    (16, "Shifting"),
    (17, "Muscle O2"),
    (18, "Rd Pod"),
    (22, "Headphones"),
    (28, "Tank Pressure"),
];

pub static SENSOR_SETTINGS: TableDef = TableDef {
    groups: ["Garmin", "SensorSettings", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "AntID", &[]),
        tag(2, "SensorSettingsName", &[]),
        tag(10, "WheelSizeManual", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(11, "CalibrationFactor", &[ValueConv(|v, _| v / 10)]),
        tag(21, "WheelSizeAuto", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(32, "Product", &[]),
        tag(33, "Manufacturer", &[PrintMap(MANUFACTURER)]),
        tag(45, "UseForSpeed", &[PrintMap(USE_STATUS)]),
        tag(46, "UseForDistance", &[PrintMap(USE_STATUS)]),
        tag(51, "ConnectionType", &[PrintMap(CONNECTION_TYPE)]),
        tag(52, "SensorDeviceType", &[PrintMap(SENSOR_DEVICE_TYPE)]),
        tag(91, "ProductName", &[]),
    ],
    ..TableDef::new("Garmin::SensorSettings")
};

pub static SESSION_TRIGGER: Names = &[
    (0, "Activity End"),
    (1, "Manual"),
    (2, "Auto Multi Sport"),
    (3, "Fitness Equipment"),
];

pub static DISPLAY_MEASURE: Names = &[(0, "Metric"), (1, "Statute"), (2, "Nautical")];

pub static WIND_DATA_STATUS: Names = &[(0, "Disabled"), (1, "Enabled")];

pub static SESSION: TableDef = TableDef {
    groups: ["Garmin", "Session", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Event", &[PrintMap(EVENT_ENUM)]),
        tag(1, "EventType", &[PrintMap(EVENT_TYPE)]),
        tag(2, "GPSDateTime", &[
            Group2("Time"),
            IsTimeStamp,
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(4, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(5, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(6, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(7, "TotalElapsedTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(8, "TotalTimerTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(9, "TotalDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(10, "TotalCycles", &[PrintConv(|v, _| cat![v, " cycles"])]),
        tag(11, "TotalCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(13, "TotalFatCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(14, "AvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(15, "MaxSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(16, "AvgHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(17, "MaxHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(18, "AvgCadence", &[PrintConv(|v, _| cat![v, " rpm"])]),
        tag(19, "MaxCadence", &[PrintConv(|v, _| cat![v, " rpm"])]),
        tag(20, "AvgPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(21, "MaxPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(22, "TotalAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(23, "TotalDescent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(24, "TotalTrainingEffect", &[ValueConv(|v, _| v / 10)]),
        tag(25, "FirstLapIndex", &[]),
        tag(26, "NumLaps", &[]),
        tag(27, "EventGroup", &[]),
        tag(28, "Trigger", &[PrintMap(SESSION_TRIGGER)]),
        tag(29, "NECLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(30, "NECLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(31, "SWCLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(32, "SWCLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(33, "NumLengths", &[PrintConv(|v, _| cat![v, " lengths"])]),
        tag(34, "NormalizedPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(35, "TrainingStressScore", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " tss"])]),
        tag(36, "IntensityFactor", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " if"])]),
        tag(37, "LeftRightBalance", &[]),
        tag(38, "GPSDestLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(39, "GPSDestLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(41, "AvgStrokeCount", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " strokes/lap"])]),
        tag(42, "AvgStrokeDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(43, "SwimStroke", &[PrintMap(SWIM_STROKE)]),
        tag(44, "PoolLength", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(45, "ThresholdPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(46, "PoolLengthUnit", &[PrintMap(DISPLAY_MEASURE)]),
        tag(47, "NumActiveLengths", &[PrintConv(|v, _| cat![v, " lengths"])]),
        tag(48, "TotalWork", &[PrintConv(|v, _| cat![v, " J"])]),
        tag(49, "AvgAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(50, "MaxAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(51, "GPSAccuracy", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(52, "AvgGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(53, "AvgPosGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(54, "AvgNegGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(55, "MaxPosGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(56, "MaxNegGrade", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(57, "AvgTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(58, "MaxTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(59, "TotalMovingTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(60, "AvgPosVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(61, "AvgNegVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(62, "MaxPosVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(63, "MaxNegVerticalSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(64, "MinHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(65, "TimeInHRZone", &[]),
        tag(66, "TimeInSpeedZone", &[]),
        tag(67, "TimeInCadenceZone", &[]),
        tag(68, "TimeInPowerZone", &[]),
        tag(69, "AvgLapTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(70, "BestLapIndex", &[]),
        tag(71, "MinAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(78, "WorkTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(79, "AvgSwimCadence", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " strokes/length"])]),
        tag(80, "AvgSwolf", &[]),
        tag(82, "PlayerScore", &[]),
        tag(83, "OpponentScore", &[]),
        tag(84, "OpponentName", &[]),
        tag(85, "StrokeCount", &[]),
        tag(86, "ZoneCount", &[]),
        tag(87, "MaxBallSpeed", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(88, "AvgBallSpeed", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(89, "AvgVerticalOscillation", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(90, "AvgStanceTimePercent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(91, "AvgStanceTime", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " ms"])]),
        tag(92, "AvgFractionalCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(93, "MaxFractionalCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(94, "TotalFractionalCycles", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " cycles"])]),
        tag(95, "AvgTotalHemoglobinConc", &[]),
        tag(96, "MinTotalHemoglobinConc", &[]),
        tag(97, "MaxTotalHemoglobinConc", &[]),
        tag(98, "AvgSaturatedHemoglobinPercent", &[]),
        tag(99, "MinSaturatedHemoglobinPercent", &[]),
        tag(100, "MaxSaturatedHemoglobinPercent", &[]),
        tag(101, "AvgLeftTorqueEffectiveness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(102, "AvgRightTorqueEffectiveness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(103, "AvgLeftPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(104, "AvgRightPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(105, "AvgCombinedPedalSmoothness", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(110, "SportProfileName", &[]),
        tag(111, "SportIndex", &[]),
        tag(112, "TimeStanding", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(113, "StandCount", &[]),
        tag(114, "AvgLeftPco", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(115, "AvgRightPco", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(116, "AvgLeftPowerPhase", &[]),
        tag(117, "AvgLeftPowerPhasePeak", &[]),
        tag(118, "AvgRightPowerPhase", &[]),
        tag(119, "AvgRightPowerPhasePeak", &[]),
        tag(120, "AvgPowerPosition", &[]),
        tag(121, "MaxPowerPosition", &[]),
        tag(122, "AvgCadencePosition", &[]),
        tag(123, "MaxCadencePosition", &[]),
        tag(124, "EnhancedAvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(125, "EnhancedMaxSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(126, "EnhancedAvgAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(127, "EnhancedMinAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(128, "EnhancedMaxAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(129, "AvgLevMotorPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(130, "MaxLevMotorPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(131, "LevBatteryConsumption", &[ValueConv(|v, _| v / 2), PrintConv(|v, _| cat![v, " %"])]),
        tag(132, "AvgVerticalRatio", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(133, "AvgStanceTimeBalance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(134, "AvgStepLength", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(137, "TotalAnaerobicTrainingEffect", &[ValueConv(|v, _| v / 10)]),
        tag(139, "AvgVam", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(140, "AvgDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(141, "MaxDepth", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(142, "SurfaceInterval", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " s"])]),
        tag(143, "StartCns", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(144, "EndCns", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(145, "StartN2", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(146, "EndN2", &[ValueConv(|v, _| v / 1), PrintConv(|v, _| cat![v, " %"])]),
        tag(147, "AvgRespirationRate", &[]),
        tag(148, "MaxRespirationRate", &[]),
        tag(149, "MinRespirationRate", &[]),
        tag(150, "MinTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(151, "TotalSets", &[]),
        tag(152, "Volume", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " kg"])]),
        tag(155, "O2Toxicity", &[PrintConv(|v, _| cat![v, " OTUs"])]),
        tag(156, "DiveNumber", &[]),
        tag(168, "TrainingLoadPeak", &[ValueConv(|v, _| v / 65536)]),
        tag(169, "EnhancedAvgRespirationRate", &[
            ValueConv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " Breaths/min"]),
        ]),
        tag(170, "EnhancedMaxRespirationRate", &[
            ValueConv(|v, _| v / 100),
            PrintConv(|v, _| cat![v, " Breaths/min"]),
        ]),
        tag(177, "CaloriesConsumed", &[]),
        tag(178, "EstSweatLoss", &[PrintConv(|v, _| cat![v, " ml"])]),
        tag(179, "FluidConsumed", &[PrintConv(|v, _| cat![v, " ml"])]),
        tag(180, "EnhancedMinRespirationRate", &[ValueConv(|v, _| v / 100)]),
        tag(181, "TotalGrit", &[PrintConv(|v, _| cat![v, " kGrit"])]),
        tag(182, "TotalFlow", &[PrintConv(|v, _| cat![v, " Flow"])]),
        tag(183, "JumpCount", &[]),
        tag(185, "ExecutionScore", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(186, "AvgGrit", &[PrintConv(|v, _| cat![v, " kGrit"])]),
        tag(187, "AvgFlow", &[PrintConv(|v, _| cat![v, " Flow"])]),
        tag(188, "PrimaryBenefit", &[PrintMap(BENEFIT)]),
        tag(192, "WorkoutFeel", &[]),
        tag(193, "WorkoutRpe", &[]),
        tag(194, "AvgSPO2", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(195, "AvgStress", &[PrintConv(|v, _| cat![v, " %"])]),
        tag(196, "MetabolicCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(197, "SDRRHRV", &[PrintConv(|v, _| cat![v, " mS"])]),
        tag(198, "RMSSD_HRV", &[PrintConv(|v, _| cat![v, " mS"])]),
        tag(199, "TotalFractionalAscent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(200, "TotalFractionalDescent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(202, "RecoveryHeartRate", &[]),
        tag(205, "BeginningPotential", &[]),
        tag(206, "EndingPotential", &[]),
        tag(207, "MinStamina", &[]),
        tag(208, "AvgCoreTemperature", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(209, "MinCoreTemperature", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(210, "MaxCoreTemperature", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " C"])]),
        tag(211, "GradeAdjustedSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(212, "WindData", &[PrintMap(WIND_DATA_STATUS)]),
        tag(215, "BeginningBodyBattery", &[]),
        tag(216, "EndingBodyBattery", &[]),
        tag(220, "PackWeight", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " kg"])]),
        tag(222, "StepSpeedLossDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " cm/s"])]),
        tag(223, "StepSpeedLossPercent", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(224, "AvgForce", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " N"])]),
        tag(225, "MaxForce", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " N"])]),
        tag(226, "NormalizedForce", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " N"])]),
    ],
    ..TableDef::new("Garmin::Session")
};

pub static SET_TYPE: Names = &[(0, "Rest"), (1, "Active")];

pub static SET: TableDef = TableDef {
    groups: ["Garmin", "Set", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Duration", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(3, "Repetitions", &[]),
        tag(4, "Weight", &[ValueConv(|v, _| v / 16), PrintConv(|v, _| cat![v, " kg"])]),
        tag(5, "SetType", &[PrintMap(SET_TYPE)]),
        tag(6, "StartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(7, "Category", &[]),
        tag(8, "CategorySubtype", &[]),
        tag(9, "WeightDisplayUnit", &[PrintMap(FIT_BASE_UNIT)]),
        tag(10, "MessageIndex", &[]),
        tag(11, "WktStepIndex", &[]),
    ],
    ..TableDef::new("Garmin::Set")
};

pub static SHOT: TableDef = TableDef {
    groups: ["Garmin", "Shot", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "HoleNumber", &[]),
        tag(2, "StartPositionLat", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(3, "StartPositionLong", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(4, "EndPositionLat", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(5, "EndPositionLong", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(7, "ClubType", &[]),
    ],
    ..TableDef::new("Garmin::Shot")
};

pub static SKIN_TEMP_OVERNIGHT: TableDef = TableDef {
    groups: ["Garmin", "SkinTempOvernight", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(1, "AverageDeviation", &[]),
        tag(2, "Average_7DayDeviation", &[]),
        tag(4, "NightlyValue", &[]),
    ],
    ..TableDef::new("Garmin::SkinTempOvernight")
};

pub static SLAVE_DEVICE: TableDef = TableDef {
    groups: ["Garmin", "SlaveDevice", "Device"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Manufacturer", &[PrintMap(MANUFACTURER)]), tag(1, "Product", &[])],
    ..TableDef::new("Garmin::SlaveDevice")
};

pub static SLEEP_ASSESSMENT: TableDef = TableDef {
    groups: ["Garmin", "SleepAssessment", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "CombinedAwakeScore", &[]),
        tag(1, "AwakeTimeScore", &[]),
        tag(2, "AwakeningsCountScore", &[]),
        tag(3, "DeepSleepScore", &[]),
        tag(4, "SleepDurationScore", &[]),
        tag(5, "LightSleepScore", &[]),
        tag(6, "OverallSleepScore", &[]),
        tag(7, "SleepQualityScore", &[]),
        tag(8, "SleepRecoveryScore", &[]),
        tag(9, "RemSleepScore", &[]),
        tag(10, "SleepRestlessnessScore", &[]),
        tag(11, "AwakeningsCount", &[]),
        tag(14, "InterruptionsScore", &[]),
        tag(15, "AverageStressDuringSleep", &[ValueConv(|v, _| v / 100)]),
    ],
    ..TableDef::new("Garmin::SleepAssessment")
};

pub static SLEEP_DATA_INFO: TableDef = TableDef {
    groups: ["Garmin", "SleepDataInfo", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "SampleLength", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(2, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(4, "Version", &[]),
    ],
    ..TableDef::new("Garmin::SleepDataInfo")
};

pub static SLEEP_DISRUPTION_SEVERITY: Names = &[(0, "None"), (1, "Low"), (2, "Medium"), (3, "High")];

pub static SLEEP_DISRUPTION_OVERNIGHT_SEVERITY: TableDef = TableDef {
    groups: ["Garmin", "SleepDisruptOvernight", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Severity", &[PrintMap(SLEEP_DISRUPTION_SEVERITY)])],
    ..TableDef::new("Garmin::SleepDisruptionOvernightSeverity")
};

pub static SLEEP_DISRUPTION_SEVERITY_PERIOD: TableDef = TableDef {
    groups: ["Garmin", "SleepDisruptPeriod", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Severity", &[PrintMap(SLEEP_DISRUPTION_SEVERITY)])],
    ..TableDef::new("Garmin::SleepDisruptionSeverityPeriod")
};

pub static SLEEP_LEVEL_ENUM: Names = &[(0, "Unmeasurable"), (1, "Awake"), (2, "Light"), (3, "Deep"), (4, "Rem")];

pub static SLEEP_LEVEL: TableDef = TableDef {
    groups: ["Garmin", "SleepLevel", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "SleepLevel", &[PrintMap(SLEEP_LEVEL_ENUM)])],
    ..TableDef::new("Garmin::SleepLevel")
};

pub static SLEEP_RESTLESS_MOMENTS: TableDef = TableDef {
    groups: ["Garmin", "SleepRestlessMoments", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(1, "RestlessMomentsCount", &[]), tag(2, "Durations", &[PrintConv(|v, _| cat![v, " s"])])],
    ..TableDef::new("Garmin::SleepRestlessMoments")
};

pub static SLEEP_SCHEDULE: TableDef = TableDef {
    groups: ["Garmin", "SleepSchedule", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "BedTime", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "WakeTime", &[PrintConv(|v, _| cat![v, " s"])]),
    ],
    ..TableDef::new("Garmin::SleepSchedule")
};

pub static SOFTWARE: TableDef = TableDef {
    groups: ["Garmin", "Software", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(3, "Version", &[ValueConv(|v, _| v / 100)]), tag(5, "PartNumber", &[])],
    ..TableDef::new("Garmin::Software")
};

pub static SPEED_ZONE: TableDef = TableDef {
    groups: ["Garmin", "SpeedZone", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "HighValue", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(1, "SpeedZoneName", &[]),
    ],
    ..TableDef::new("Garmin::SpeedZone")
};

pub static SPLIT_TYPE: Names = &[
    (1, "Ascent Split"),
    (2, "Descent Split"),
    (3, "Interval Active"),
    (4, "Interval Rest"),
    (5, "Interval Warmup"),
    (6, "Interval Cooldown"),
    (7, "Interval Recovery"),
    (8, "Interval Other"),
    (9, "Climb Active"),
    (10, "Climb Rest"),
    (11, "Surf Active"),
    (12, "Run Active"),
    (13, "Run Rest"),
    (14, "Workout Round"),
    (17, "Rwd Run"),
    (18, "Rwd Walk"),
    (21, "Windsurf Active"),
    (22, "Rwd Stand"),
    (23, "Transition"),
    (28, "Ski Lift Split"),
    (29, "Ski Run Split"),
];

pub static SPLIT: TableDef = TableDef {
    groups: ["Garmin", "Split", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "SplitType", &[PrintMap(SPLIT_TYPE)]),
        tag(1, "TotalElapsedTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(2, "TotalTimerTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(3, "TotalDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "AvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(7, "StartDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(9, "GPSDateTime", &[
            Group2("Time"),
            IsTimeStamp,
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(11, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(12, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(13, "TotalAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(14, "TotalDescent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(15, "AvgHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(16, "MaxHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(21, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(22, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(23, "GPSDestLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(24, "GPSDestLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(25, "MaxSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(26, "AvgVertSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(27, "EndTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(28, "TotalCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(29, "AvgCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(30, "MaxCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(32, "AvgTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(33, "MaxTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(34, "MinTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(35, "AvgVerticalOscillation", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(36, "AvgVerticalRatio", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(37, "AvgStanceTime", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " ms"])]),
        tag(38, "AvgStanceTimeBalance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(39, "AvgStepLength", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(40, "AvgPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(41, "MaxPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(42, "NormalizedPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(67, "LapIndex", &[]),
        tag(74, "StartElevation", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(79, "RestingCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(93, "GradeAdjustedSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(94, "AvgHRV", &[]),
        tag(95, "MaxHRV", &[]),
        tag(105, "PedalingTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(106, "CruisingTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(107, "BeginningPotential", &[]),
        tag(108, "EndingPotential", &[]),
        tag(109, "MinStamina", &[]),
        tag(110, "TotalMovingTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(130, "StepSpeedLossDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " cm/s"])]),
        tag(131, "StepSpeedLossPercentage", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
    ],
    ..TableDef::new("Garmin::Split")
};

pub static SPLIT_SUMMARY: TableDef = TableDef {
    groups: ["Garmin", "SplitSummary", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "SplitType", &[PrintMap(SPLIT_TYPE)]),
        tag(3, "NumSplits", &[]),
        tag(4, "TotalTimerTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(5, "TotalDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(6, "AvgSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(7, "MaxSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(8, "TotalAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(9, "TotalDescent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(10, "AvgHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(11, "MaxHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(12, "AvgVertSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(13, "TotalCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(14, "AvgCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(15, "MaxCadence", &[ValueConv(|v, _| v / 128), PrintConv(|v, _| cat![v, " rpm"])]),
        tag(17, "AvgTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(19, "MinTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(20, "AvgVerticalOscillation", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(21, "AvgVerticalRatio", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(22, "AvgStanceTime", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " ms"])]),
        tag(24, "AvgStepLength", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " mm"])]),
        tag(25, "AvgPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(26, "MaxPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(27, "NormalizedPower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(52, "AvgSplitAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(53, "MaxSplitAscent", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(60, "MaxSplitDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(64, "RestingCalories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(72, "AvgHRV", &[]),
        tag(73, "MaxHRV", &[]),
        tag(77, "TotalMovingTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(79, "FirstStartTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(83, "StepSpeedLossDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " cm/s"])]),
        tag(84, "StepSpeedLossPercentage", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
    ],
    ..TableDef::new("Garmin::SplitSummary")
};

pub static SPLIT_TIME: TableDef = TableDef {
    groups: ["Garmin", "SplitTime", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Time", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(2, "SplitTime", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(3, "SplitDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "SplitSpeeds", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(9, "StartPositionLat", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(10, "StartPositionLong", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(11, "EndPositionLat", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(12, "EndPositionLong", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(13, "StartAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
        tag(14, "EndAltitude", &[ValueConv(|v, _| v / 5 - 500), PrintConv(|v, _| cat![v, " m"])]),
    ],
    ..TableDef::new("Garmin::SplitTime")
};

pub static NAVIGATION_PROMPT: Names = &[(1, "Text Only"), (2, "Map")];

pub static SPORT: TableDef = TableDef {
    groups: ["Garmin", "Sport", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(1, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(3, "SportName", &[]),
        tag(15, "PopularityRouting", &[PrintMap(SWITCH)]),
        tag(17, "NavigationPrompt", &[PrintMap(NAVIGATION_PROMPT)]),
        tag(18, "SharpBendWarnings", &[PrintMap(SWITCH)]),
        tag(21, "WorkoutVideos", &[PrintMap(SWITCH)]),
        tag(22, "HighTrafficRoadWarnings", &[PrintMap(SWITCH)]),
        tag(23, "RoadHazardWarnings", &[PrintMap(SWITCH)]),
        tag(24, "UnpavedRoadWarnings", &[PrintMap(SWITCH)]),
    ],
    ..TableDef::new("Garmin::Sport")
};

pub static STRESS_LEVEL: TableDef = TableDef {
    groups: ["Garmin", "StressLevel", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "StressLevelValue", &[]),
        tag(1, "StressLevelTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "BodyBattery", &[]),
    ],
    ..TableDef::new("Garmin::StressLevel")
};

pub static TANK_SUMMARY: TableDef = TableDef {
    groups: ["Garmin", "TankSummary", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Sensor", &[]),
        tag(1, "StartPressure", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " bar"])]),
        tag(2, "EndPressure", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " bar"])]),
        tag(3, "VolumeUsed", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " L"])]),
    ],
    ..TableDef::new("Garmin::TankSummary")
};

pub static TANK_UPDATE: TableDef = TableDef {
    groups: ["Garmin", "TankUpdate", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Sensor", &[]),
        tag(1, "Pressure", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " bar"])]),
    ],
    ..TableDef::new("Garmin::TankUpdate")
};

pub static THREE_D_SENSOR_CALIBRATION: TableDef = TableDef {
    groups: ["Garmin", "ThreeDSensorCal", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "SensorType", &[PrintMap(SENSOR_TYPE)]),
        tag(1, "CalibrationFactor", &[]),
        tag(2, "CalibrationDivisor", &[PrintConv(|v, _| cat![v, " counts"])]),
        tag(3, "LevelShift", &[]),
        tag(4, "OffsetCal", &[]),
        tag(5, "OrientationMatrix", &[]),
    ],
    ..TableDef::new("Garmin::ThreeDSensorCalibration")
};

pub static HR_ZONE_CALC: Names = &[(0, "Custom"), (1, "Percent Max HR"), (2, "Percent HRr"), (3, "Percent Lthr")];

pub static PWR_ZONE_CALC: Names = &[(0, "Custom"), (1, "Percent Ftp")];

pub static TIME_IN_ZONE: TableDef = TableDef {
    groups: ["Garmin", "TimeInZone", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ReferenceMesg", &[PrintMap(MESG_NUM)]),
        tag(1, "ReferenceIndex", &[]),
        tag(2, "TimeInHRZone", &[]),
        tag(3, "TimeInSpeedZone", &[]),
        tag(4, "TimeInCadenceZone", &[]),
        tag(5, "TimeInPowerZone", &[]),
        tag(6, "HRZoneHighBoundary", &[]),
        tag(7, "SpeedZoneHighBoundary", &[]),
        tag(8, "CadenceZoneHighBondary", &[]),
        tag(9, "PowerZoneHighBoundary", &[]),
        tag(10, "HRCalcType", &[PrintMap(HR_ZONE_CALC)]),
        tag(11, "MaxHeartRate", &[]),
        tag(12, "RestingHeartRate", &[]),
        tag(13, "ThresholdHeartRate", &[]),
        tag(14, "PwrCalcType", &[PrintMap(PWR_ZONE_CALC)]),
        tag(15, "FunctionalThresholdPower", &[]),
    ],
    ..TableDef::new("Garmin::TimeInZone")
};

pub static TIME_STAMP_CORRELATION: TableDef = TableDef {
    groups: ["Garmin", "TSCorrelation", "Time"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "FractionalTimeStamp", &[ValueConv(|v, _| v / 32768), PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "SystemTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(2, "FractionalSystemTimeStamp", &[ValueConv(|v, _| v / 32768), PrintConv(|v, _| cat![v, " s"])]),
        tag(3, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
        tag(4, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
        tag(5, "SystemTimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]),
    ],
    ..TableDef::new("Garmin::TimeStampCorrelation")
};

pub static TOTALS: TableDef = TableDef {
    groups: ["Garmin", "Totals", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TimerTime", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(1, "Distance", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(2, "Calories", &[PrintConv(|v, _| cat![v, " kcal"])]),
        tag(3, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(4, "ElapsedTime", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(5, "Sessions", &[]),
        tag(6, "ActiveTime", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(9, "SportIndex", &[]),
        tag(10, "ActivityProfile", &[]),
    ],
    ..TableDef::new("Garmin::Totals")
};

pub static TRAINING_FILE: TableDef = TableDef {
    groups: ["Garmin", "TrainingFile", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TrainingFileType", &[PrintMap(FILE)]),
        tag(1, "Manufacturer", &[PrintMap(MANUFACTURER)]),
        tag(2, "Product", &[]),
        tag(3, "SerialNumber", &[]),
        tag(4, "TimeCreated", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Garmin::TrainingFile")
};

pub static TRAINING_LOAD: TableDef = TableDef {
    groups: ["Garmin", "TrainingLoad", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(3, "AcuteTrainingLoad", &[]), tag(4, "ChronicTrainingLoad", &[])],
    ..TableDef::new("Garmin::TrainingLoad")
};

pub static TRAINING_READINESS_LEVEL: Names = &[(1, "Poor"), (2, "Low"), (3, "Moderate"), (4, "High"), (5, "Prime")];

pub static TRAINING_READINESS: TableDef = TableDef {
    groups: ["Garmin", "TrainingReadiness", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "TrainingReadiness", &[]),
        tag(1, "Level", &[PrintMap(TRAINING_READINESS_LEVEL)]),
        tag(20, "LocalTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, false)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Garmin::TrainingReadiness")
};

pub static AUTO_LAP_MODE: Names = &[(0, "time"), (1, "Distance"), (2, "Position"), (6, "Manual Only")];

pub static AUTO_PAUSE_SETTING: Names = &[(0, "Off"), (1, "When Stopped"), (2, "Custom")];

pub static POWER_AVERAGING: Names = &[(0, "Include Zeros"), (1, "Do Not Include Zeros")];

pub static AUTO_SCROLL_MODE: Names = &[(0, "Off"), (1, "Slow"), (2, "Medium"), (3, "Fast")];

pub static SATELLITES: Names = &[
    (0, "Off"),
    (1, "GPS Only"),
    (2, "GPS Glonass"),
    (3, "Ultra Trac"),
    (5, "GPS Galileo"),
    (7, "All Systems"),
    (8, "All Multi Band"),
    (9, "Auto Select"),
];

pub static VOLUME: Names = &[(1, "Ounces"), (2, "Milliliters")];

pub static SELF_EVALUATION_STATUS: Names = &[(0, "Off"), (1, "Workouts Only"), (2, "Always")];

pub static TOUCH_STATUS: Names = &[(0, "Off"), (1, "On"), (2, "System"), (3, "Map Only")];

pub static RUNNING_POWER_MODE: Names = &[(0, "Off"), (1, "Accessory Mode"), (2, "Wrist Only"), (3, "Smart Mode")];

pub static CLIMB_PRO_MODE: Names = &[(1, "When Navigating"), (2, "Always")];

pub static CLIMB_DETECTION: Names = &[
    (1, "Cat 4"),
    (2, "Cat 3"),
    (3, "Cat 2"),
    (4, "Cat 1"),
    (5, "Hc"),
    (6, "Uncategorized"),
];

pub static CLIMB_PRO_TERRAIN: Names = &[(0, "Paved"), (1, "Unpaved"), (3, "Mixed")];

pub static TRAINING_SETTINGS: TableDef = TableDef {
    groups: ["Garmin", "TrainingSettings", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(2, "VirtualPartnerPace", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(3, "AutoLapMode", &[PrintMap(AUTO_LAP_MODE)]),
        tag(4, "AutoLapDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(7, "AutoPause", &[PrintMap(AUTO_PAUSE_SETTING)]),
        tag(8, "AutoPauseThreshold", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(12, "PowerAveraging", &[PrintMap(POWER_AVERAGING)]),
        tag(15, "AutoScroll", &[PrintMap(AUTO_SCROLL_MODE)]),
        tag(18, "TimerStartPrompt", &[PrintMap(SWITCH)]),
        tag(22, "PoolLength", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(25, "AutoSleep", &[PrintMap(SWITCH)]),
        tag(27, "Satellites", &[PrintMap(SATELLITES)]),
        tag(31, "TargetDistance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(32, "TargetSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(33, "TargetTime", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(35, "ThreeDSpeed", &[PrintMap(SWITCH)]),
        tag(36, "ThreeDDistance", &[PrintMap(SWITCH)]),
        tag(37, "AutoClimb", &[PrintMap(SWITCH)]),
        tag(40, "AutoClimbInvertColors", &[PrintMap(SWITCH)]),
        tag(41, "AutoClimbVerticalSpeed", &[ValueConv(|v, _| v / 27.778), PrintConv(|v, _| cat![v, " m/h"])]),
        tag(42, "AutoClimbModeSwitch", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(46, "LapKey", &[PrintMap(SWITCH)]),
        tag(50, "WorkoutTargetAlerts", &[PrintMap(SWITCH)]),
        tag(51, "TimerStartAuto", &[PrintMap(SWITCH)]),
        tag(52, "TimerStartSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(53, "SegmentAlerts", &[PrintMap(SWITCH)]),
        tag(57, "CountdownStart", &[PrintMap(SWITCH)]),
        tag(63, "ClimbPro", &[PrintMap(SWITCH)]),
        tag(67, "TrackConsumption", &[PrintMap(SWITCH)]),
        tag(69, "BottleSize", &[]),
        tag(70, "Volume", &[PrintMap(VOLUME)]),
        tag(80, "MinimumRideDuration", &[PrintConv(|v, _| cat![v, " s"])]),
        tag(86, "LaneNumber", &[]),
        tag(87, "BroadcastHeartRate", &[PrintMap(SWITCH)]),
        tag(93, "SelfEvaluation", &[PrintMap(SELF_EVALUATION_STATUS)]),
        tag(102, "SpeedPro", &[PrintMap(SWITCH)]),
        tag(103, "Touch", &[PrintMap(TOUCH_STATUS)]),
        tag(106, "RecordTemperature", &[PrintMap(SWITCH)]),
        tag(109, "RunningPowerMode", &[PrintMap(RUNNING_POWER_MODE)]),
        tag(110, "AccountForWind", &[PrintMap(SWITCH)]),
        tag(111, "ClimbProMode", &[PrintMap(CLIMB_PRO_MODE)]),
        tag(117, "ClimbDetection", &[PrintMap(CLIMB_DETECTION)]),
        tag(119, "ClimbProTerrain", &[PrintMap(CLIMB_PRO_TERRAIN)]),
        tag(153, "PreciseTargetSpeed", &[ValueConv(|v, _| v / 1000000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(1001, "GPS", &[PrintMap(SWITCH)]),
        tag(1002, "Glonass", &[PrintMap(SWITCH)]),
        tag(1003, "Galileo", &[PrintMap(SWITCH)]),
        tag(1004, "Beidou", &[PrintMap(SWITCH)]),
    ],
    ..TableDef::new("Garmin::TrainingSettings")
};

pub static GENDER: Names = &[(0, "Female"), (1, "Male")];

pub static USER_METRICS: TableDef = TableDef {
    groups: ["Garmin", "UserMetrics", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "VO2Max", &[ValueConv(|v, _| v / 292.5714286), PrintConv(|v, _| cat![v, " ml/kg/min"])]),
        tag(1, "Age", &[PrintConv(|v, _| cat![v, " yrs"])]),
        tag(2, "Height", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(3, "Weight", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " kg"])]),
        tag(4, "Gender", &[PrintMap(GENDER)]),
        tag(6, "MaxHR", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(8, "RemainingRecoveryTime", &[PrintConv(|v, _| cat![v, " min"])]),
        tag(11, "Lthr", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(12, "Ltpower", &[PrintConv(|v, _| cat![v, " watts"])]),
        tag(13, "Ltspeed", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " km/h"])]),
        tag(15, "BeginningBodyBattery", &[]),
        tag(16, "StartOfActivity", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(19, "FirstVO2Max", &[ValueConv(|v, _| v / 18724.57143), PrintConv(|v, _| cat![v, " ml/kg/min"])]),
        tag(32, "BeginningPotential", &[]),
        tag(35, "EndOfPreviousActivity", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(39, "WakeUpTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("Garmin::UserMetrics")
};

pub static LANGUAGE: Names = &[
    (0, "English"),
    (1, "French"),
    (2, "Italian"),
    (3, "German"),
    (4, "Spanish"),
    (5, "Croatian"),
    (6, "Czech"),
    (7, "Danish"),
    (8, "Dutch"),
    (9, "Finnish"),
    (10, "Greek"),
    (11, "Hungarian"),
    (12, "Norwegian"),
    (13, "Polish"),
    (14, "Portuguese"),
    (15, "Slovakian"),
    (16, "Slovenian"),
    (17, "Swedish"),
    (18, "Russian"),
    (19, "Turkish"),
    (20, "Latvian"),
    (21, "Ukrainian"),
    (22, "Arabic"),
    (23, "Farsi"),
    (24, "Bulgarian"),
    (25, "Romanian"),
    (26, "Chinese"),
    (27, "Japanese"),
    (28, "Korean"),
    (29, "Taiwanese"),
    (30, "Thai"),
    (31, "Hebrew"),
    (32, "Brazilian Portuguese"),
    (33, "Indonesian"),
    (34, "Malaysian"),
    (35, "Vietnamese"),
    (36, "Burmese"),
    (37, "Mongolian"),
    (254, "Custom"),
];

pub static DISPLAY_HEART: Names = &[(0, "BPM"), (1, "Max"), (2, "Reserve")];

pub static DISPLAY_POWER: Names = &[(0, "W"), (1, "Percent Ftp")];

pub static ACTIVITY_CLASS: Names = &[(100, "Level Max")];

pub static DISPLAY_POSITION: Names = &[
    (0, "Degree"),
    (1, "Degree Minute"),
    (2, "Degree Minute Second"),
    (3, "Austrian Grid"),
    (4, "British Grid"),
    (5, "Dutch Grid"),
    (6, "Hungarian Grid"),
    (7, "Finnish Grid"),
    (8, "German Grid"),
    (9, "Icelandic Grid"),
    (10, "Indonesian Equatorial"),
    (11, "Indonesian Irian"),
    (12, "Indonesian Southern"),
    (13, "India Zone 0"),
    (14, "India Zone IA"),
    (15, "India Zone IB"),
    (16, "India Zone IIA"),
    (17, "India Zone IIB"),
    (18, "India Zone IIIA"),
    (19, "India Zone IIIB"),
    (20, "India Zone IVA"),
    (21, "India Zone IVB"),
    (22, "Irish Transverse"),
    (23, "Irish Grid"),
    (24, "Loran"),
    (25, "Maidenhead Grid"),
    (26, "Mgrs Grid"),
    (27, "New Zealand Grid"),
    (28, "New Zealand Transverse"),
    (29, "Qatar Grid"),
    (30, "Modified Swedish Grid"),
    (31, "Swedish Grid"),
    (32, "South African Grid"),
    (33, "Swiss Grid"),
    (34, "Taiwan Grid"),
    (35, "United States Grid"),
    (36, "Utm Ups Grid"),
    (37, "West Malayan"),
    (38, "Borneo RSO"),
    (39, "Estonian Grid"),
    (40, "Latvian Grid"),
    (41, "Swedish Ref 99 Grid"),
];

pub static GENDER_X: Names = &[(0, "Female"), (1, "Male"), (2, "Not Specified")];

pub static USER_PROFILE: TableDef = TableDef {
    groups: ["Garmin", "UserProfile", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "FriendlyName", &[]),
        tag(1, "Gender", &[PrintMap(GENDER)]),
        tag(2, "Age", &[PrintConv(|v, _| cat![v, " years"])]),
        tag(3, "Height", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "Weight", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " kg"])]),
        tag(5, "Language", &[PrintMap(LANGUAGE)]),
        tag(6, "ElevSetting", &[PrintMap(DISPLAY_MEASURE)]),
        tag(7, "WeightSetting", &[PrintMap(DISPLAY_MEASURE)]),
        tag(8, "RestingHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(9, "DefaultMaxRunningHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(10, "DefaultMaxBikingHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(11, "DefaultMaxHeartRate", &[PrintConv(|v, _| cat![v, " bpm"])]),
        tag(12, "HRSetting", &[PrintMap(DISPLAY_HEART)]),
        tag(13, "SpeedSetting", &[PrintMap(DISPLAY_MEASURE)]),
        tag(14, "DistSetting", &[PrintMap(DISPLAY_MEASURE)]),
        tag(16, "PowerSetting", &[PrintMap(DISPLAY_POWER)]),
        tag(17, "ActivityClass", &[PrintMap(ACTIVITY_CLASS)]),
        tag(18, "PositionSetting", &[PrintMap(DISPLAY_POSITION)]),
        tag(21, "TemperatureSetting", &[PrintMap(DISPLAY_MEASURE)]),
        tag(22, "LocalID", &[]),
        tag(23, "GlobalID", &[]),
        tag(24, "YearOfBirth", &[ValueConv(|v, _| v - -1900)]),
        tag(28, "WakeTime", &[]),
        tag(29, "SleepTime", &[]),
        tag(30, "HeightSetting", &[PrintMap(DISPLAY_MEASURE)]),
        tag(31, "UserRunningStepLength", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(32, "UserWalkingStepLength", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m"])]),
        tag(37, "Ltspeed", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " km/h"])]),
        tag(41, "TimeLast-LthrUpdate", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(47, "DepthSetting", &[PrintMap(DISPLAY_MEASURE)]),
        tag(49, "DiveCount", &[]),
        tag(62, "GenderX", &[PrintMap(GENDER_X)]),
    ],
    ..TableDef::new("Garmin::UserProfile")
};

pub static VIDEO: TableDef = TableDef {
    groups: ["Garmin", "Video", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "URL", &[]),
        tag(1, "HostingProvider", &[]),
        tag(2, "Duration", &[PrintConv(|v, _| cat![v, " ms"])]),
    ],
    ..TableDef::new("Garmin::Video")
};

pub static VIDEO_CLIP: TableDef = TableDef {
    groups: ["Garmin", "VideoClip", "Video"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ClipNumber", &[]),
        tag(1, "StartTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(2, "StartTimeStamp_ms", &[]),
        tag(3, "EndTimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(4, "EndTimeStamp_ms", &[]),
        tag(6, "ClipStart", &[PrintConv(|v, _| cat![v, " ms"])]),
        tag(7, "ClipEnd", &[PrintConv(|v, _| cat![v, " ms"])]),
    ],
    ..TableDef::new("Garmin::VideoClip")
};

pub static VIDEO_DESCRIPTION: TableDef = TableDef {
    groups: ["Garmin", "VideoDescr", "Video"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "MessageCount", &[]), tag(1, "Text", &[])],
    ..TableDef::new("Garmin::VideoDescription")
};

pub static VIDEO_FRAME: TableDef = TableDef {
    groups: ["Garmin", "VideoFrame", "Video"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "TimeStamp_ms", &[Group2("Time"), PrintConv(|v, _| cat![v, " ms"])]), tag(1, "FrameNumber", &[])],
    ..TableDef::new("Garmin::VideoFrame")
};

pub static VIDEO_TITLE: TableDef = TableDef {
    groups: ["Garmin", "VideoTitle", "Video"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "MessageCount", &[]), tag(1, "Text", &[])],
    ..TableDef::new("Garmin::VideoTitle")
};

pub static WATCHFACE_MODE: Names = &[(0, "Digital"), (1, "Analog"), (2, "Connect IQ"), (3, "Disabled")];

pub static WATCHFACE_SETTINGS: TableDef = TableDef {
    groups: ["Garmin", "WatchfaceSettings", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Mode", &[PrintMap(WATCHFACE_MODE)]), tag(1, "Layout", &[])],
    ..TableDef::new("Garmin::WatchfaceSettings")
};

pub static WAYPOINT_ACTION: Names = &[(0, "Add To Existing"), (1, "Replace Existing"), (2, "Delete All")];

pub static WAYPOINT_HANDLING: TableDef = TableDef {
    groups: ["Garmin", "WaypointHandling", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[tag(0, "Action", &[PrintMap(WAYPOINT_ACTION)])],
    ..TableDef::new("Garmin::WaypointHandling")
};

pub static WEATHER_SEVERITY: Names = &[
    (0, "Unknown"),
    (1, "Warning"),
    (2, "Watch"),
    (3, "Advisory"),
    (4, "Statement"),
];

pub static WEATHER_SEVERE_TYPE: Names = &[
    (0, "Unspecified"),
    (1, "Tornado"),
    (2, "Tsunami"),
    (3, "Hurricane"),
    (4, "Extreme Wind"),
    (5, "Typhoon"),
    (6, "Inland Hurricane"),
    (7, "Hurricane Force Wind"),
    (8, "Waterspout"),
    (9, "Severe Thunderstorm"),
    (10, "Wreckhouse Winds"),
    (11, "Les Suetes Wind"),
    (12, "Avalanche"),
    (13, "Flash Flood"),
    (14, "Tropical Storm"),
    (15, "Inland Tropical Storm"),
    (16, "Blizzard"),
    (17, "Ice Storm"),
    (18, "Freezing Rain"),
    (19, "Debris Flow"),
    (20, "Flash Freeze"),
    (21, "Dust Storm"),
    (22, "High Wind"),
    (23, "Winter Storm"),
    (24, "Heavy Freezing Spray"),
    (25, "Extreme Cold"),
    (26, "Wind Chill"),
    (27, "Cold Wave"),
    (28, "Heavy Snow Alert"),
    (29, "Lake Effect Blowing Snow"),
    (30, "Snow Squall"),
    (31, "Lake Effect Snow"),
    (32, "Winter Weather"),
    (33, "Sleet"),
    (34, "Snowfall"),
    (35, "Snow And Blowing Snow"),
    (36, "Blowing Snow"),
    (37, "Snow Alert"),
    (38, "Arctic Outflow"),
    (39, "Freezing Drizzle"),
    (40, "Storm"),
    (41, "Storm Surge"),
    (42, "Rainfall"),
    (43, "Areal Flood"),
    (44, "Coastal Flood"),
    (45, "Lakeshore Flood"),
    (46, "Excessive Heat"),
    (47, "Heat"),
    (48, "Weather"),
    (49, "High Heat And Humidity"),
    (50, "Humidex And Health"),
    (51, "Humidex"),
    (52, "Gale"),
    (53, "Freezing Spray"),
    (54, "Special Marine"),
    (55, "Squall"),
    (56, "Strong Wind"),
    (57, "Lake Wind"),
    (58, "Marine Weather"),
    (59, "Wind"),
    (60, "Small Craft Hazardous Seas"),
    (61, "Hazardous Seas"),
    (62, "Small Craft"),
    (63, "Small Craft Winds"),
    (64, "Small Craft Rough Bar"),
    (65, "High Water Level"),
    (66, "Ashfall"),
    (67, "Freezing Fog"),
    (68, "Dense Fog"),
    (69, "Dense Smoke"),
    (70, "Blowing Dust"),
    (71, "Hard Freeze"),
    (72, "Freeze"),
    (73, "Frost"),
    (74, "Fire Weather"),
    (75, "Flood"),
    (76, "Rip Tide"),
    (77, "High Surf"),
    (78, "Smog"),
    (79, "Air Quality"),
    (80, "Brisk Wind"),
    (81, "Air Stagnation"),
    (82, "Low Water"),
    (83, "Hydrological"),
    (84, "Special Weather"),
];

pub static WEATHER_ALERT: TableDef = TableDef {
    groups: ["Garmin", "WeatherAlert", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "ReportID", &[]),
        tag(1, "IssueTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(2, "ExpireTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(3, "Severity", &[PrintMap(WEATHER_SEVERITY)]),
        tag(4, "WeatherAlertType", &[PrintMap(WEATHER_SEVERE_TYPE)]),
    ],
    ..TableDef::new("Garmin::WeatherAlert")
};

pub static WEATHER_REPORT: Names = &[(0, "Current"), (1, "Hourly Forecast"), (2, "Daily Forecast")];

pub static WEATHER_STATUS: Names = &[
    (0, "Clear"),
    (1, "Partly Cloudy"),
    (2, "Mostly Cloudy"),
    (3, "Rain"),
    (4, "Snow"),
    (5, "Windy"),
    (6, "Thunderstorms"),
    (7, "Wintry Mix"),
    (8, "Fog"),
    (11, "Hazy"),
    (12, "Hail"),
    (13, "Scattered Showers"),
    (14, "Scattered Thunderstorms"),
    (15, "Unknown Precipitation"),
    (16, "Light Rain"),
    (17, "Heavy Rain"),
    (18, "Light Snow"),
    (19, "Heavy Snow"),
    (20, "Light Rain Snow"),
    (21, "Heavy Rain Snow"),
    (22, "Cloudy"),
];

pub static DAY_OF_WEEK: Names = &[
    (0, "Sunday"),
    (1, "Monday"),
    (2, "Tuesday"),
    (3, "Wednesday"),
    (4, "Thursday"),
    (5, "Friday"),
    (6, "Saturday"),
];

pub static WEATHER_CONDITIONS: TableDef = TableDef {
    groups: ["Garmin", "WeatherConditions", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "WeatherReport", &[PrintMap(WEATHER_REPORT)]),
        tag(1, "Temperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(2, "Condition", &[PrintMap(WEATHER_STATUS)]),
        tag(3, "WindDirection", &[PrintConv(|v, _| cat![v, " degrees"])]),
        tag(4, "WindSpeed", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " m/s"])]),
        tag(5, "PrecipitationProbability", &[]),
        tag(6, "TemperatureFeelsLike", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(7, "RelativeHumidity", &[]),
        tag(8, "Location", &[]),
        tag(9, "GPSDateTime", &[
            Group2("Time"),
            IsTimeStamp,
            ValueConv(|v, _| unix_time(v + 631065600, true)),
            PrintConv(print_date),
        ]),
        tag(10, "GPSLatitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(11, "GPSLongitude", &[
            Group2("Location"),
            RawConv(|v, _| unless(v == 0x7fffffff, v)),
            ValueConv(|v, _| v * 180 / 0x80000000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(12, "DayOfWeek", &[PrintMap(DAY_OF_WEEK)]),
        tag(13, "HighTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(14, "LowTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
    ],
    ..TableDef::new("Garmin::WeatherConditions")
};

pub static WEIGHT_SCALE: TableDef = TableDef {
    groups: ["Garmin", "WeightScale", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Weight", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " kg"])]),
        tag(1, "PercentFat", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(2, "PercentHydration", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " %"])]),
        tag(3, "VisceralFatMass", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " kg"])]),
        tag(4, "BoneMass", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " kg"])]),
        tag(5, "MuscleMass", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " kg"])]),
        tag(7, "BasalMet", &[ValueConv(|v, _| v / 4), PrintConv(|v, _| cat![v, " kcal/day"])]),
        tag(8, "PhysiqueRating", &[]),
        tag(9, "ActiveMet", &[ValueConv(|v, _| v / 4), PrintConv(|v, _| cat![v, " kcal/day"])]),
        tag(10, "MetabolicAge", &[PrintConv(|v, _| cat![v, " years"])]),
        tag(11, "VisceralFatRating", &[]),
        tag(12, "UserProfileIndex", &[]),
        tag(13, "Bmi", &[ValueConv(|v, _| v / 10), PrintConv(|v, _| cat![v, " kg/m^2"])]),
    ],
    ..TableDef::new("Garmin::WeightScale")
};

pub static WKT_STEP_DURATION: Names = &[
    (0, "time"),
    (1, "Distance"),
    (2, "HR Less Than"),
    (3, "HR Greater Than"),
    (4, "Calories"),
    (5, "Open"),
    (6, "Repeat Until Steps Cmplt"),
    (7, "Repeat Until Time"),
    (8, "Repeat Until Distance"),
    (9, "Repeat Until Calories"),
    (10, "Repeat Until HR Less Than"),
    (11, "Repeat Until HR Greater Than"),
    (12, "Repeat Until Power Less Than"),
    (13, "Repeat Until Power Greater Than"),
    (14, "Power Less Than"),
    (15, "Power Greater Than"),
    (16, "Training Peaks Tss"),
    (17, "Repeat Until Power Last Lap Less Than"),
    (18, "Repeat Until Max Power Last Lap Less Than"),
    (19, "Power 3s Less Than"),
    (20, "Power 10s Less Than"),
    (21, "Power 30s Less Than"),
    (22, "Power 3s Greater Than"),
    (23, "Power 10s Greater Than"),
    (24, "Power 30s Greater Than"),
    (25, "Power Lap Less Than"),
    (26, "Power Lap Greater Than"),
    (27, "Repeat Until Training Peaks Tss"),
    (28, "Repetition Time"),
    (29, "Reps"),
    (31, "Time Only"),
];

pub static WORKOUT: TableDef = TableDef {
    groups: ["Garmin", "Workout", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(4, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(5, "Capabilities", &[PrintBits(WORKOUT_CAPABILITIES)]),
        tag(6, "NumValidSteps", &[]),
        tag(8, "WorkoutName", &[]),
        tag(9, "DurationType", &[PrintMap(WKT_STEP_DURATION)]),
        tag(10, "DurationValue", &[]),
        tag(11, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(14, "PoolLength", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(15, "PoolLengthUnit", &[PrintMap(DISPLAY_MEASURE)]),
        tag(17, "WorkoutDescription", &[]),
        tag(20, "WorkoutIndex", &[]),
        tag(21, "Time", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        tag(22, "Distance", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
    ],
    ..TableDef::new("Garmin::Workout")
};

pub static WORKOUT_SCHEDULE: TableDef = TableDef {
    groups: ["Garmin", "WorkoutSchedule", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "WorkoutIndex", &[]),
        tag(3, "EstBenefit", &[PrintMap(BENEFIT)]),
        tag(5, "EstAerobicTe", &[ValueConv(|v, _| v / 10)]),
        tag(6, "EstAnaerTe", &[ValueConv(|v, _| v / 10)]),
        tag(7, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(9, "Duration", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
    ],
    ..TableDef::new("Garmin::WorkoutSchedule")
};

pub static WORKOUT_SESSION: TableDef = TableDef {
    groups: ["Garmin", "WorkoutSess", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "Sport", &[PrintMap(SPORT_ENUM)]),
        tag(1, "SubSport", &[PrintMap(SUB_SPORT)]),
        tag(2, "NumValidSteps", &[]),
        tag(3, "FirstStepIndex", &[]),
        tag(4, "PoolLength", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " m"])]),
        tag(5, "PoolLengthUnit", &[PrintMap(DISPLAY_MEASURE)]),
    ],
    ..TableDef::new("Garmin::WorkoutSession")
};

pub static WKT_STEP_TARGET: Names = &[
    (0, "Speed"),
    (1, "Heart Rate"),
    (2, "Open"),
    (3, "Cadence"),
    (4, "Power"),
    (5, "Grade"),
    (6, "Resistance"),
    (7, "Power 3s"),
    (8, "Power 10s"),
    (9, "Power 30s"),
    (10, "Power Lap"),
    (11, "Swim Stroke"),
    (12, "Speed Lap"),
    (13, "Heart Rate Lap"),
];

pub static WORKOUT_EQUIPMENT: Names = &[
    (0, "None"),
    (1, "Swim Fins"),
    (2, "Swim Kickboard"),
    (3, "Swim Paddles"),
    (4, "Swim Pull Buoy"),
    (5, "Swim Snorkel"),
];

pub static WORKOUT_STEP: TableDef = TableDef {
    groups: ["Garmin", "WorkoutStep", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "WktStepName", &[]),
        tag(1, "DurationType", &[PrintMap(WKT_STEP_DURATION)]),
        tag(2, "DurationValue", &[]),
        tag(3, "TargetType", &[PrintMap(WKT_STEP_TARGET)]),
        tag(4, "TargetValue", &[]),
        tag(5, "CustomTargetValueLow", &[]),
        tag(6, "CustomTargetValueHigh", &[]),
        tag(7, "Intensity", &[PrintMap(INTENSITY)]),
        tag(8, "Notes", &[]),
        tag(9, "Equipment", &[PrintMap(WORKOUT_EQUIPMENT)]),
        tag(10, "ExerciseCategory", &[PrintMap(EXERCISE_CATEGORY)]),
        tag(11, "ExerciseName", &[]),
        tag(12, "ExerciseWeight", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " kg"])]),
        tag(13, "WeightDisplayUnit", &[PrintMap(FIT_BASE_UNIT)]),
        tag(18, "SkipLastRecover", &[PrintMap(YES_NO)]),
        tag(19, "SecondaryTargetType", &[PrintMap(WKT_STEP_TARGET)]),
        tag(20, "SecondaryTargetValue", &[]),
        tag(21, "SecondaryCustomTargetValueLow", &[]),
        tag(22, "SecondaryCustomTargetValueHigh", &[]),
        tag(31, "WorkoutIndex", &[]),
    ],
    ..TableDef::new("Garmin::WorkoutStep")
};

pub static ZONES_TARGET: TableDef = TableDef {
    groups: ["Garmin", "ZonesTarget", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(1, "MaxHeartRate", &[]),
        tag(2, "ThresholdHeartRate", &[]),
        tag(3, "FunctionalThresholdPower", &[]),
        tag(5, "HRCalcType", &[PrintMap(HR_ZONE_CALC)]),
        tag(7, "PwrCalcType", &[PrintMap(PWR_ZONE_CALC)]),
    ],
    ..TableDef::new("Garmin::ZonesTarget")
};
