// SPDX-License-Identifier: GPL-3.0-or-later
//! Read vCard and iCalendar meta information.

use super::{print_date, Cx};
use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Lookup for iCalendar components (used to generate family 1 group names if top level)
pub static IS_COMPONENT: &[&str] = &["Alarm", "Event", "Freebusy", "Journal", "Timezone", "Todo"];

/// VCard tags Note: The case of all tag ID's is normalized to lowercase with uppercase first letter.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Document"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        key("Adr", "Address", &[Group2("Location")]),
        key("Anniversary", "", &[]),
        key("Bday", "Birthday", &[Group2("Time"), ValueConv(birthday_value), PrintConv(print_date)]),
        key("Email", "", &[]),
        key("Fn", "FormattedName", &[Group2("Author")]),
        key("Gender", "", &[]),
        key("Geo", "Geolocation", &[Group2("Location"), ValueConv(|v, _| re!("^geo:").replace(v, ""))]),
        key("Impp", "IMPP", &[]),
        key("Lang", "Language", &[]),
        key("Logo", "", &[]),
        key("N", "Name", &[Group2("Author")]),
        key("Nickname", "", &[]),
        key("Note", "", &[]),
        key("Org", "Organization", &[]),
        key("Photo", "", &[Group2("Preview")]),
        key("Prodid", "Software", &[]),
        key("Rev", "Revision", &[]),
        key("Sound", "", &[]),
        key("Tel", "Telephone", &[]),
        key("Title", "JobTitle", &[]),
        key("Tz", "TimeZone", &[Group2("Time")]),
        key("Uid", "UID", &[]),
        key("Url", "URL", &[]),
        key("Version", "VCardVersion", &[Description("VCard Version")]),
        key("X-abdate", "ABDate", &[Group2("Time"), ValueConv(birthday_value), PrintConv(print_date)]),
        key("X-ablabel", "ABLabel", &[PrintConv(|v, _| re!(r"^_\$!<(.*)>!\$_$").replace(v, "$1"))]),
        key("X-abrelatednames", "ABRelatedNames", &[]),
        key("X-abuid", "AB_UID", &[]),
        key("X-aim", "AIM", &[]),
        key("X-icq", "ICQ", &[]),
        key("X-socialprofile", "SocialProfile", &[]),
    ],
    ..TableDef::new("VCard::Main")
};

pub static V_CALENDAR: TableDef = TableDef {
    groups: ["", "VCalendar", "Document"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        key("Acknowledged", "Acknowledged", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Action", "", &[]),
        key("Attach", "Attachment", &[]),
        key("Attendee", "", &[]),
        key("Calscale", "CalendarScale", &[]),
        key("Categories", "", &[]),
        key("Class", "Classification", &[]),
        key("Comment", "", &[]),
        key("Completed", "DateTimeCompleted", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Contact", "", &[]),
        key("Created", "DateCreated", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Description", "", &[]),
        key("Dtend", "DateTimeEnd", &[Group2("Time"), ValueConv(birthday_value), PrintConv(print_date)]),
        key("Dtstamp", "DateTimeStamp", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Dtstart", "DateTimeStart", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Due", "DateTimeDue", &[Group2("Time"), ValueConv(birthday_value), PrintConv(print_date)]),
        key("Duration", "", &[]),
        key("Exdate", "ExceptionDateTimes", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Freebusy", "FreeBusyTime", &[]),
        key("Geo", "Geolocation", &[Group2("Location"), ValueConv(|v, _| re!("^geo:").replace(v, ""))]),
        key("Last-modified", "ModifyDate", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Location", "Location", &[Group2("Location")]),
        key("Method", "", &[]),
        key("Organizer", "", &[]),
        key("Percent-complete", "PercentComplete", &[]),
        key("Priority", "", &[]),
        key("Prodid", "Software", &[]),
        key("Rdate", "RecurrenceDateTimes", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Recurrence-id", "RecurrenceID", &[]),
        key("Related-to", "RelatedTo", &[]),
        key("Repeat", "", &[]),
        key("Request-status", "RequestStatus", &[]),
        key("Resources", "", &[]),
        key("Rrule", "RecurrenceRule", &[Group2("Time")]),
        key("Sequence", "SequenceNumber", &[]),
        key("Status", "", &[]),
        key("Summary", "", &[]),
        key("Transp", "TimeTransparency", &[]),
        key("Trigger", "", &[]),
        key("Tzid", "TimezoneID", &[Group2("Time")]),
        key("Tzname", "TimezoneName", &[Group2("Time")]),
        key("Tzoffsetfrom", "TimezoneOffsetFrom", &[Group2("Time")]),
        key("Tzoffsetto", "TimezoneOffsetTo", &[Group2("Time")]),
        key("Tzurl", "TimeZoneURL", &[Group2("Time")]),
        key("Uid", "UID", &[]),
        key("Url", "URL", &[]),
        key("Version", "VCalendarVersion", &[Description("VCalendar Version")]),
        key("X-apple-calendar-color", "CalendarColor", &[]),
        key("X-apple-default-alarm", "DefaultAlarm", &[]),
        key("X-apple-local-default-alarm", "LocalDefaultAlarm", &[]),
        key("X-microsoft-cdo-alldayevent", "AllDayEvent", &[]),
        key("X-microsoft-cdo-appt-sequence", "AppointmentSequence", &[]),
        key("X-microsoft-cdo-busystatus", "BusyStatus", &[]),
        key("X-microsoft-cdo-importance", "Importance", &[PrintMap(&[(0, "Low"), (1, "Normal"), (2, "High")])]),
        key("X-microsoft-cdo-insttype", "InstanceType", &[PrintMap(&[
            (0, "Non-recurring Appointment"),
            (1, "Recurring Appointment"),
            (2, "Single Instance of Recurring Appointment"),
            (3, "Exception to Recurring Appointment"),
        ])]),
        key("X-microsoft-cdo-intendedstatus", "IntendedBusyStatus", &[]),
        key("X-microsoft-cdo-ownerapptid", "OwnerAppointmentID", &[]),
        key("X-microsoft-disallow-counter", "DisallowCounterProposal", &[]),
        key("X-microsoft-donotforwardmeeting", "DoNotForwardMeeting", &[]),
        key("X-microsoft-locations", "MeetingLocations", &[Group2("Location")]),
        key("X-wr-alarmuid", "AlarmUID", &[]),
        key("X-wr-caldesc", "CalendarDescription", &[]),
        key("X-wr-calname", "CalendarName", &[]),
        key("X-wr-relcalid", "CalendarID", &[]),
        key("X-wr-timezone", "TimeZone2", &[Group2("Time")]),
    ],
    ..TableDef::new("VCard::VCalendar")
};

pub static V_NOTE: TableDef = TableDef {
    groups: ["", "VNote", "Document"],
    tags: &[
        key("Body", "", &[]),
        key("Dcreated", "CreateDate", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Last-modified", "ModifyDate", &[
            Group2("Time"),
            ValueConv(birthday_value),
            PrintConv(print_date),
        ]),
        key("Version", "", &[]),
    ],
    ..TableDef::new("VCard::VNote")
};

fn birthday_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = re!(r"(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})(Z?)").replace_all(v, "$1:$2:$3 $4:$5:$6$7");
    let v = re!(r"(\d{4})(\d{2})(\d{2})").replace_all(&v, "$1:$2:$3");
    re!(r"(\d{4})-(\d{2})-(\d{2})").replace_all(&v, "$1:$2:$3")
}
