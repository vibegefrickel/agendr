use super::*;

#[test]
fn weekly_mode_selects_the_weekday_of_the_event() {
    let mut state = RecurrenceEditorState::None;
    // 2026-10-14 is a Wednesday. None -> Daily -> Weekly.
    let wednesday = NaiveDate::from_ymd_opt(2026, 10, 14).unwrap();
    state.cycle_mode(1, wednesday);
    state.cycle_mode(1, wednesday);
    let RecurrenceEditorState::Structured(data) = state else {
        panic!("weekly mode is structured");
    };
    assert_eq!(data.rule.frequency, RecurrenceFrequency::Weekly);
    assert_eq!(data.rule.days_of_week, vec!["WE".to_owned()]);
}

#[test]
fn weekday_codes_round_trip_and_unknown_codes_give_none() {
    let codes = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    for (day, code) in WeekdayCursor::ALL.into_iter().zip(codes) {
        assert_eq!(day.code(), code);
        assert_eq!(WeekdayCursor::from_code(code), Some(day));
    }
    assert_eq!(WeekdayCursor::from_code("XX"), None);
    assert_eq!(WeekdayCursor::from_code("mo"), None);
}

#[test]
fn chrono_weekdays_map_to_the_weekday_row() {
    // 2026-11-02 is a Monday.
    let monday = NaiveDate::from_ymd_opt(2026, 11, 2).unwrap();
    for (offset, day) in WeekdayCursor::ALL.into_iter().enumerate() {
        let date = monday + chrono::Duration::days(i64::try_from(offset).unwrap());
        assert_eq!(WeekdayCursor::from_weekday(date.weekday()), day);
    }
}

#[test]
fn the_weekday_cursor_wraps_in_both_directions() {
    assert_eq!(WeekdayCursor::Sunday.move_by(1), WeekdayCursor::Monday);
    assert_eq!(WeekdayCursor::Monday.move_by(-1), WeekdayCursor::Sunday);
    assert_eq!(WeekdayCursor::Tuesday.move_by(2), WeekdayCursor::Thursday);
}
