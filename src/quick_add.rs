//! Deterministic, offline Quick Add parsing. The parser receives all context
//! explicitly, the zone included, so it never depends on the machine clock or `EventKit`.

use crate::{
    app::ClockZone,
    config::EventConfig,
    model::{Alarm, CalendarInfo, EventTimeInput, RecurrenceFrequency, RecurrenceRule},
};
use chrono::{
    DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAddDraft {
    pub title: String,
    pub time: EventTimeInput,
    pub calendar_id: String,
    pub location: String,
    pub notes: String,
    pub recurrence: Vec<RecurrenceRule>,
    pub alarms: Vec<Alarm>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickAddStatus {
    Ready,
    Incomplete,
    Ambiguous,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAddParseResult {
    pub status: QuickAddStatus,
    pub draft: Option<QuickAddDraft>,
    pub recognized_tokens: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct QuickAddContext<'a> {
    /// The current time in the zone of the app clock. Dates and times parse in this zone.
    pub reference: DateTime<ClockZone>,
    pub selected_date: NaiveDate,
    pub event: &'a EventConfig,
    pub calendars: &'a [CalendarInfo],
}

/// Parsing precedence: quoted control tokens, calendar/location tokens,
/// absolute/relative/weekday date, time range/single time, all-day, then title.
pub fn parse(input: &str, context: QuickAddContext<'_>) -> QuickAddParseResult {
    let mut words = lex(input);
    let mut recognized = vec![];
    let mut warnings = vec![];
    let mut calendar_id = None;
    let mut location = String::new();
    let mut recurrence = vec![];
    let mut alarms = vec![];

    for word in &mut words {
        if word.used {
            continue;
        }
        if let Some(value) = word.text.strip_prefix('#') {
            let matches = context
                .calendars
                .iter()
                .filter(|c| c.title.eq_ignore_ascii_case(value))
                .collect::<Vec<_>>();
            word.used = true;
            recognized.push(format!("calendar:{value}"));
            match matches.as_slice() {
                [calendar] => calendar_id = Some(calendar.id.clone()),
                [] => return invalid(recognized, vec!["Calendar was not found".into()]),
                _ => {
                    return ambiguous(recognized, vec![format!("Calendar “{value}” is ambiguous")]);
                }
            }
        } else if let Some(value) = word.text.strip_prefix('@') {
            if value.is_empty() {
                return invalid(recognized, vec!["Location is empty".into()]);
            }
            location = value.into();
            word.used = true;
            recognized.push(format!("location:{value}"));
        } else if let Some(value) = word.text.strip_prefix("/repeat:") {
            let frequency = match value.to_ascii_lowercase().as_str() {
                "daily" => RecurrenceFrequency::Daily,
                "weekly" => RecurrenceFrequency::Weekly,
                "monthly" => RecurrenceFrequency::Monthly,
                "yearly" => RecurrenceFrequency::Yearly,
                _ => return invalid(recognized, vec!["Unsupported repeat value".into()]),
            };
            recurrence.push(RecurrenceRule {
                frequency,
                interval: 1,
                days_of_week: vec![],
                occurrence_count: None,
                end_date: None,
            });
            word.used = true;
            recognized.push(format!("repeat:{value}"));
        } else if let Some(value) = word.text.strip_prefix("/alert:") {
            let seconds = parse_alarm(value).ok_or(());
            let Ok(seconds) = seconds else {
                return invalid(recognized, vec!["Invalid alert value".into()]);
            };
            alarms.push(Alarm {
                relative_seconds: Some(-seconds),
                absolute_date: None,
                is_editable: true,
            });
            word.used = true;
            recognized.push(format!("alert:{value}"));
        }
    }
    let (date, all_day) =
        match take_dates(&mut words, context.reference.date_naive(), &mut recognized) {
            Ok(found) => found,
            Err(message) => return invalid(recognized, vec![message]),
        };
    let (time, range_end) = match take_times(&mut words, &mut recognized) {
        Ok(found) => found,
        Err(message) => return invalid(recognized, vec![message]),
    };
    let title = words
        .iter()
        .filter(|word| !word.used)
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned();
    if title.is_empty() {
        return QuickAddParseResult {
            status: QuickAddStatus::Incomplete,
            draft: None,
            recognized_tokens: recognized,
            warnings: vec!["Add an event title".into()],
        };
    }
    let Some(calendar_id) = calendar_id.or_else(|| {
        context
            .calendars
            .iter()
            .find(|c| c.permissions.can_create_events)
            .map(|c| c.id.clone())
    }) else {
        return invalid(recognized, vec!["No writable calendar is available".into()]);
    };
    let date = date.unwrap_or(context.selected_date);
    if all_day && !alarms.is_empty() {
        return invalid(
            recognized,
            vec!["Relative reminders for all-day events are not supported yet".into()],
        );
    }
    let zone = context.reference.timezone();
    let time = match event_time(zone, date, time, range_end, all_day, context.event) {
        Ok(time) => time,
        Err(message) => return invalid(recognized, vec![message]),
    };
    QuickAddParseResult {
        status: QuickAddStatus::Ready,
        draft: Some(QuickAddDraft {
            title,
            time,
            calendar_id,
            location,
            notes: String::new(),
            recurrence,
            alarms,
        }),
        recognized_tokens: recognized,
        warnings: std::mem::take(&mut warnings),
    }
}

/// Mark the date words; return the date and the all-day flag.
fn take_dates(
    words: &mut [Word],
    today: NaiveDate,
    recognized: &mut Vec<String>,
) -> Result<(Option<NaiveDate>, bool), String> {
    let mut date = None;
    let mut all_day = false;
    for word in words {
        if word.used {
            continue;
        }
        if is_all_day(&word.text) {
            all_day = true;
            word.used = true;
            recognized.push("all-day".into());
            continue;
        }
        if let Some(value) = parse_absolute_date(&word.text) {
            if date.replace(value).is_some() {
                return Err("Conflicting dates".into());
            }
            word.used = true;
            recognized.push(format!("date:{}", word.text));
            continue;
        }
        if let Some(value) = parse_relative_date(&word.text, today) {
            if date.replace(value).is_some() {
                return Err("Conflicting dates".into());
            }
            word.used = true;
            recognized.push(format!("date:{}", word.text));
            continue;
        }
        if let Some(value) = parse_weekday(&word.text, today) {
            if date.replace(value).is_some() {
                return Err("Conflicting dates".into());
            }
            word.used = true;
            recognized.push(format!("weekday:{}", word.text));
        }
    }
    Ok((date, all_day))
}

/// Mark the time words; return the start time and the range end.
fn take_times(
    words: &mut [Word],
    recognized: &mut Vec<String>,
) -> Result<(Option<NaiveTime>, Option<NaiveTime>), String> {
    let mut time = None;
    let mut range_end = None;
    for word in words {
        if word.used {
            continue;
        }
        if let Some((start, end)) = parse_range(&word.text) {
            if time.replace(start).is_some() || range_end.replace(end).is_some() {
                return Err("Conflicting times".into());
            }
            if end <= start {
                return Err("End time must be after start time".into());
            }
            word.used = true;
            recognized.push(format!("time:{}", word.text));
            continue;
        }
        if looks_like_time(&word.text) {
            let Some(value) = parse_time(&word.text) else {
                return Err(format!("Invalid time: {}", word.text));
            };
            if time.replace(value).is_some() {
                return Err("Conflicting times".into());
            }
            word.used = true;
            recognized.push(format!("time:{}", word.text));
        }
    }
    Ok((time, range_end))
}

/// Build the event time from the parsed date and times, in the zone of the app clock.
fn event_time(
    zone: ClockZone,
    date: NaiveDate,
    time: Option<NaiveTime>,
    range_end: Option<NaiveTime>,
    all_day: bool,
    event: &EventConfig,
) -> Result<EventTimeInput, String> {
    if all_day {
        let Some(end_date_exclusive) = date.checked_add_signed(Duration::days(1)) else {
            return Err("All-day end date is out of range".into());
        };
        return EventTimeInput::all_day(date, end_date_exclusive);
    }
    let start_time = time.unwrap_or_else(|| default_time(event));
    let Some(start) = local_datetime(zone, date, start_time) else {
        return Err("Time is invalid in the local timezone".into());
    };
    let end = if let Some(end_time) = range_end {
        local_datetime(zone, date, end_time)
    } else {
        Some(start + Duration::minutes(i64::from(event.default_duration_minutes)))
    };
    let Some(end) = end else {
        return Err("End time is invalid in the local timezone".into());
    };
    EventTimeInput::timed(start.with_timezone(&Utc), end.with_timezone(&Utc))
}

#[derive(Debug)]
struct Word {
    text: String,
    used: bool,
}
fn lex(input: &str) -> Vec<Word> {
    let mut out = vec![];
    let mut chars = input.chars().peekable();
    while chars.peek().is_some() {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let Some(first) = chars.next() else { break };
        let mut value = String::new();
        value.push(first);
        if matches!(first, '#' | '@') && chars.peek() == Some(&'"') {
            chars.next();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                value.push(c);
            }
        } else {
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                value.push(c);
            }
        }
        out.push(Word {
            text: value,
            used: false,
        });
    }
    out
}
fn invalid(recognized_tokens: Vec<String>, warnings: Vec<String>) -> QuickAddParseResult {
    QuickAddParseResult {
        status: QuickAddStatus::Invalid,
        draft: None,
        recognized_tokens,
        warnings,
    }
}
fn ambiguous(recognized_tokens: Vec<String>, warnings: Vec<String>) -> QuickAddParseResult {
    QuickAddParseResult {
        status: QuickAddStatus::Ambiguous,
        draft: None,
        recognized_tokens,
        warnings,
    }
}
fn parse_absolute_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .or_else(|| NaiveDate::parse_from_str(value, "%d.%m.%Y").ok())
}
fn parse_relative_date(value: &str, today: NaiveDate) -> Option<NaiveDate> {
    match value.to_ascii_lowercase().as_str() {
        "today" | "heute" => Some(today),
        "tomorrow" | "morgen" => Some(today + Duration::days(1)),
        "yesterday" => Some(today - Duration::days(1)),
        _ => None,
    }
}
fn parse_weekday(value: &str, today: NaiveDate) -> Option<NaiveDate> {
    let target = match value.to_ascii_lowercase().as_str() {
        "monday" | "mon" | "montag" => Weekday::Mon,
        "tuesday" | "tue" | "dienstag" => Weekday::Tue,
        "wednesday" | "wed" | "mittwoch" => Weekday::Wed,
        "thursday" | "thu" | "donnerstag" => Weekday::Thu,
        "friday" | "fri" | "freitag" => Weekday::Fri,
        "saturday" | "sat" | "samstag" => Weekday::Sat,
        "sunday" | "sun" | "sonntag" => Weekday::Sun,
        _ => return None,
    };
    let delta = (i64::from(target.num_days_from_monday())
        - i64::from(today.weekday().num_days_from_monday())
        + 7)
        % 7;
    Some(today + Duration::days(if delta == 0 { 7 } else { delta }))
}
fn parse_time(value: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(value, "%H:%M").ok()
}
/// A time word starts with a digit, so that "re:" in a title stays a word.
fn looks_like_time(value: &str) -> bool {
    value.contains(':')
        && !value.contains("//")
        && value
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_digit())
}
fn parse_range(value: &str) -> Option<(NaiveTime, NaiveTime)> {
    let (a, b) = value.split_once('-').or_else(|| value.split_once('–'))?;
    Some((parse_time(a)?, parse_time(b)?))
}
fn is_all_day(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "all-day" | "allday" | "ganztägig"
    )
}
/// Splits the unit by character, because a byte split panics on a non-ASCII last character.
/// The count is unsigned, because an alert after the start is not an alert.
fn parse_alarm(value: &str) -> Option<i64> {
    let unit = value.chars().next_back()?;
    let count = i64::from(value.strip_suffix(unit)?.parse::<u32>().ok()?);
    let seconds = match unit {
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => return None,
    };
    // A product that does not fit into i64 is not a valid alert. No product is i64::MIN,
    // because each factor has an odd divisor, so the negation at the call site is safe.
    count.checked_mul(seconds)
}
/// The start time when the config holds no valid `default_start_time`.
// Const evaluation rejects an invalid time at build time.
const FALLBACK_START: NaiveTime = NaiveTime::from_hms_opt(9, 0, 0).expect("valid fallback time");

fn default_time(config: &EventConfig) -> NaiveTime {
    NaiveTime::parse_from_str(&config.default_start_time, "%H:%M").unwrap_or(FALLBACK_START)
}
fn local_datetime(
    zone: ClockZone,
    date: NaiveDate,
    time: NaiveTime,
) -> Option<DateTime<ClockZone>> {
    match zone.from_local_datetime(&NaiveDateTime::new(date, time)) {
        chrono::LocalResult::Single(value) | chrono::LocalResult::Ambiguous(value, _) => {
            Some(value)
        }
        chrono::LocalResult::None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;
    fn calendars() -> Vec<CalendarInfo> {
        vec![CalendarInfo {
            id: "personal".into(),
            source_id: String::new(),
            permissions: crate::model::CalendarPermissions {
                can_create_events: true,
                ..Default::default()
            },
            title: "Personal".into(),
            account: String::new(),
            provider: String::new(),
            color: String::new(),
            is_writable: true,
            enabled: true,
        }]
    }
    fn ctx(calendars: &[CalendarInfo]) -> QuickAddContext<'_> {
        QuickAddContext {
            reference: ClockZone::Machine
                .with_ymd_and_hms(2026, 8, 22, 16, 0, 0)
                .single()
                .unwrap(),
            selected_date: NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
            event: Box::leak(Box::new(EventConfig::default())),
            calendars,
        }
    }
    #[test]
    fn parses_dates_times_languages_and_tokens() {
        let c = calendars();
        let r = parse("Lunch tomorrow 13:00 #Personal @\"Munich Office\"", ctx(&c));
        assert_eq!(r.status, QuickAddStatus::Ready);
        let draft = r.draft.unwrap();
        assert_eq!(draft.title, "Lunch");
        assert_eq!(draft.location, "Munich Office");
        assert_eq!(draft.calendar_id, "personal");
        let (start, _) = draft.time.as_timed_range().unwrap();
        assert_eq!(
            start.with_timezone(&Local).date_naive(),
            NaiveDate::from_ymd_opt(2026, 8, 23).unwrap()
        );
        assert_eq!(
            start.with_timezone(&Local).time(),
            NaiveTime::from_hms_opt(13, 0, 0).unwrap()
        );
        let gym = parse("Gym heute 19:00", ctx(&c));
        assert_eq!(
            gym.draft
                .unwrap()
                .time
                .as_timed_range()
                .unwrap()
                .0
                .with_timezone(&Local)
                .date_naive(),
            NaiveDate::from_ymd_opt(2026, 8, 22).unwrap()
        );
        let friday = parse("Meeting Freitag 10:00", ctx(&c));
        assert_eq!(
            friday
                .draft
                .unwrap()
                .time
                .as_timed_range()
                .unwrap()
                .0
                .with_timezone(&Local)
                .date_naive(),
            NaiveDate::from_ymd_opt(2026, 8, 28).unwrap()
        );
    }
    #[test]
    fn parses_absolute_range_all_day_and_diagnostics() {
        let c = calendars();
        let r = parse("Dentist 20.09.2026 14:30", ctx(&c));
        assert_eq!(
            r.draft
                .unwrap()
                .time
                .as_timed_range()
                .unwrap()
                .0
                .with_timezone(&Local)
                .date_naive(),
            NaiveDate::from_ymd_opt(2026, 9, 20).unwrap()
        );
        let r = parse("Dinner tomorrow 18:00-20:30", ctx(&c));
        let d = r.draft.unwrap();
        assert_eq!(
            d.time
                .as_timed_range()
                .unwrap()
                .1
                .with_timezone(&Local)
                .time(),
            NaiveTime::from_hms_opt(20, 30, 0).unwrap()
        );
        assert_eq!(
            parse("Vacation morgen all-day", ctx(&c))
                .draft
                .unwrap()
                .time
                .as_all_day_range(),
            Some((
                NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
                NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
            ))
        );
        assert_eq!(
            parse("Lunch tomorrow 25:00", ctx(&c)).status,
            QuickAddStatus::Invalid
        );
        assert_eq!(
            parse("Meeting tomorrow 2026-09-20 10:00", ctx(&c)).status,
            QuickAddStatus::Invalid
        );
        assert_eq!(
            parse("Meeting 10:00 14:00", ctx(&c)).status,
            QuickAddStatus::Invalid
        );
        assert_eq!(
            parse("tomorrow 13:00", ctx(&c)).status,
            QuickAddStatus::Incomplete
        );
    }

    #[test]
    fn all_day_quick_add_keeps_calendar_dates_without_timezone_conversion() {
        let calendars = calendars();
        let expected = EventTimeInput::AllDay {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        };
        let first = parse("Holiday 2026-09-10 all-day", ctx(&calendars));
        let later_context = QuickAddContext {
            reference: ClockZone::Machine
                .with_ymd_and_hms(2026, 12, 31, 23, 0, 0)
                .single()
                .unwrap(),
            ..ctx(&calendars)
        };
        let second = parse("Holiday 2026-09-10 all-day", later_context);
        assert_eq!(first.draft.unwrap().time, expected);
        assert_eq!(second.draft.unwrap().time, expected);
    }

    #[test]
    fn rejects_relative_alerts_for_all_day_events_but_keeps_timed_alerts() {
        let c = calendars();
        let all_day = parse("Holiday all-day /alert:15m", ctx(&c));
        assert_eq!(all_day.status, QuickAddStatus::Invalid);
        assert!(all_day.draft.is_none());
        let timed = parse("Meeting tomorrow 14:00 /alert:15m", ctx(&c));
        assert_eq!(timed.status, QuickAddStatus::Ready);
        assert_eq!(timed.draft.unwrap().alarms[0].relative_seconds, Some(-900));
    }

    /// A writable calendar with the given ID and title.
    fn calendar(id: &str, title: &str) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            title: title.into(),
            ..calendars().remove(0)
        }
    }

    /// The local start of a ready draft.
    fn local_start(result: QuickAddParseResult) -> NaiveDateTime {
        let draft = result.draft.unwrap();
        draft
            .time
            .as_timed_range()
            .unwrap()
            .0
            .with_timezone(&Local)
            .naive_local()
    }

    /// Asserts that `input` is invalid and gives the expected warning.
    fn assert_invalid(input: &str, warning: &str) {
        let c = calendars();
        let result = parse(input, ctx(&c));
        assert_eq!(result.status, QuickAddStatus::Invalid, "{input}");
        assert!(result.draft.is_none(), "{input}");
        assert_eq!(result.warnings, vec![warning.to_owned()], "{input}");
    }

    #[test]
    fn a_word_with_a_colon_that_is_no_time_stays_in_the_title() {
        let c = calendars();
        let result = parse("Call re: budget tomorrow 10:00", ctx(&c));
        assert_eq!(result.warnings, Vec::<String>::new());
        let draft = result.draft.expect("a title word with a colon is no time");
        assert_eq!(draft.title, "Call re: budget");
        assert_invalid("Shift 9:3x", "Invalid time: 9:3x");
    }

    #[test]
    fn a_negative_alert_count_is_invalid() {
        assert_invalid("Call tomorrow 10:00 /alert:-5m", "Invalid alert value");
    }

    #[test]
    fn alert_units_are_minutes_hours_and_days_before_the_start() {
        let c = calendars();
        for (token, seconds) in [
            ("/alert:0m", 0),
            ("/alert:2h", -7200),
            ("/alert:1d", -86400),
        ] {
            let result = parse(&format!("Call tomorrow 10:00 {token}"), ctx(&c));
            assert_eq!(
                result.draft.unwrap().alarms[0].relative_seconds,
                Some(seconds),
                "{token}"
            );
        }
    }

    #[test]
    fn alert_with_a_non_ascii_unit_is_invalid_instead_of_a_panic() {
        for token in ["/alert:5ü", "/alert:🔔", "/alert:1ｍ"] {
            assert_invalid(&format!("Call {token}"), "Invalid alert value");
        }
    }

    #[test]
    fn alert_that_overflows_the_seconds_is_invalid() {
        assert_invalid("Call /alert:9223372036854775807d", "Invalid alert value");
        assert_invalid("Call /alert:-9223372036854775808m", "Invalid alert value");
    }

    #[test]
    fn alert_without_a_count_or_a_unit_is_invalid() {
        for token in [
            "/alert:",
            "/alert:m",
            "/alert:15",
            "/alert:15w",
            "/alert:1.5h",
        ] {
            assert_invalid(&format!("Call {token}"), "Invalid alert value");
        }
    }

    #[test]
    fn repeat_accepts_the_four_frequencies_in_any_case() {
        let c = calendars();
        for (value, frequency) in [
            ("daily", RecurrenceFrequency::Daily),
            ("WEEKLY", RecurrenceFrequency::Weekly),
            ("Monthly", RecurrenceFrequency::Monthly),
            ("yearly", RecurrenceFrequency::Yearly),
        ] {
            let result = parse(&format!("Standup /repeat:{value}"), ctx(&c));
            let rule = &result.draft.unwrap().recurrence[0];
            assert_eq!(rule.frequency, frequency, "{value}");
            assert_eq!(rule.interval, 1);
        }
        assert_invalid("Standup /repeat:hourly", "Unsupported repeat value");
    }

    #[test]
    fn calendar_token_matches_one_title_without_ascii_case() {
        let c = vec![calendar("work", "Team Büro"), calendar("home", "Zuhause")];
        let result = parse("Planung #\"team büro\"", ctx(&c));
        assert_eq!(result.draft.unwrap().calendar_id, "work");
        let result = parse("Planung #zuhause", ctx(&c));
        assert_eq!(result.draft.unwrap().calendar_id, "home");
        assert!(
            result
                .recognized_tokens
                .contains(&"calendar:zuhause".to_owned())
        );
    }

    #[test]
    fn calendar_token_reports_a_missing_or_an_ambiguous_title() {
        assert_invalid("Planung #Arbeit", "Calendar was not found");
        let c = vec![calendar("a", "Work"), calendar("b", "WORK")];
        let result = parse("Planung #work", ctx(&c));
        assert_eq!(result.status, QuickAddStatus::Ambiguous);
        assert_eq!(
            result.warnings,
            vec!["Calendar “work” is ambiguous".to_owned()]
        );
    }

    #[test]
    fn without_a_writable_calendar_nothing_is_ready() {
        let mut read_only = calendar("feed", "Feiertage");
        read_only.permissions.can_create_events = false;
        let c = vec![read_only];
        let result = parse("Party tomorrow 20:00", ctx(&c));
        assert_eq!(result.status, QuickAddStatus::Invalid);
        assert_eq!(
            result.warnings,
            vec!["No writable calendar is available".to_owned()]
        );
        assert_eq!(parse("Party", ctx(&[])).status, QuickAddStatus::Invalid);
    }

    #[test]
    fn location_token_must_not_be_empty() {
        assert_invalid("Lunch @", "Location is empty");
        assert_invalid("Lunch @\"\"", "Location is empty");
    }

    #[test]
    fn title_keeps_umlauts_and_emoji_and_single_spaces() {
        let c = calendars();
        let result = parse("  Grüße   an  Jürgen 🎂  tomorrow  ", ctx(&c));
        assert_eq!(result.status, QuickAddStatus::Ready);
        assert_eq!(result.draft.unwrap().title, "Grüße an Jürgen 🎂");
        let empty = parse("", ctx(&c));
        assert_eq!(empty.status, QuickAddStatus::Incomplete);
        assert_eq!(empty.warnings, vec!["Add an event title".to_owned()]);
    }

    #[test]
    fn unterminated_quote_takes_the_rest_of_the_input() {
        let c = calendars();
        let result = parse("Lunch @\"Café am Markt 10:00", ctx(&c));
        assert_eq!(
            result.recognized_tokens,
            vec!["location:Café am Markt 10:00".to_owned()]
        );
        let draft = result.draft.unwrap();
        assert_eq!(draft.title, "Lunch");
        assert_eq!(draft.location, "Café am Markt 10:00");
    }

    #[test]
    fn each_second_date_word_is_a_conflict() {
        for input in [
            "Trip 2026-09-01 01.09.2026",
            "Trip today tomorrow",
            "Trip monday friday",
            "Trip 2026-09-01 montag",
        ] {
            assert_invalid(input, "Conflicting dates");
        }
    }

    #[test]
    fn relative_and_weekday_dates_count_from_the_reference_day() {
        let c = calendars();
        // The reference is Saturday 2026-08-22.
        for (word, day) in [
            ("yesterday", 21),
            ("Sonntag", 23),
            ("sat", 29),
            ("Samstag", 29),
            ("mon", 24),
        ] {
            let start = local_start(parse(&format!("Run {word} 07:00"), ctx(&c)));
            assert_eq!(
                start.date(),
                NaiveDate::from_ymd_opt(2026, 8, day).unwrap(),
                "{word}"
            );
        }
    }

    #[test]
    fn time_range_must_end_after_its_start_and_stay_alone() {
        assert_invalid("Shift 22:00-06:00", "End time must be after start time");
        assert_invalid("Shift 10:00-10:00", "End time must be after start time");
        assert_invalid("Shift 08:00-09:00 10:00-11:00", "Conflicting times");
        assert_invalid("Shift 08:00-9x", "Invalid time: 08:00-9x");
        assert_invalid("Shift 24:00", "Invalid time: 24:00");
    }

    #[test]
    fn time_range_accepts_an_en_dash() {
        let c = calendars();
        let draft = parse("Shift tomorrow 08:00–09:15", ctx(&c)).draft.unwrap();
        let (start, end) = draft.time.as_timed_range().unwrap();
        assert_eq!(end - start, Duration::minutes(75));
    }

    #[test]
    fn missing_time_uses_the_configured_start_and_duration_on_the_selected_date() {
        let c = calendars();
        let event = EventConfig {
            default_start_time: "07:45".into(),
            default_duration_minutes: 30,
            ..EventConfig::default()
        };
        let context = QuickAddContext {
            event: &event,
            ..ctx(&c)
        };
        let draft = parse("Yoga", context).draft.unwrap();
        let (start, end) = draft.time.as_timed_range().unwrap();
        assert_eq!(
            start.with_timezone(&Local).naive_local(),
            NaiveDate::from_ymd_opt(2026, 9, 20)
                .unwrap()
                .and_hms_opt(7, 45, 0)
                .unwrap()
        );
        assert_eq!(end - start, Duration::minutes(30));
    }

    #[test]
    fn invalid_configured_start_falls_back_to_nine_oclock() {
        let c = calendars();
        let event = EventConfig {
            default_start_time: "neun".into(),
            ..EventConfig::default()
        };
        let context = QuickAddContext {
            event: &event,
            ..ctx(&c)
        };
        assert_eq!(
            local_start(parse("Yoga", context)).time(),
            NaiveTime::from_hms_opt(9, 0, 0).unwrap()
        );
    }

    #[test]
    fn all_day_words_in_three_spellings_give_one_calendar_day() {
        let c = calendars();
        for word in ["ALL-DAY", "allday", "ganztägig"] {
            let draft = parse(&format!("Urlaub {word}"), ctx(&c)).draft.unwrap();
            assert_eq!(
                draft.time.as_all_day_range(),
                Some((
                    NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
                    NaiveDate::from_ymd_opt(2026, 9, 21).unwrap(),
                )),
                "{word}"
            );
        }
    }

    #[test]
    fn all_day_on_the_last_representable_date_is_out_of_range() {
        let c = calendars();
        let context = QuickAddContext {
            selected_date: NaiveDate::MAX,
            ..ctx(&c)
        };
        let result = parse("Ende all-day", context);
        assert_eq!(result.status, QuickAddStatus::Invalid);
        assert_eq!(
            result.warnings,
            vec!["All-day end date is out of range".to_owned()]
        );
    }
}
