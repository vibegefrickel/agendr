use super::*;

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, day).unwrap()
}

fn timeline(columns: Vec<CalendarDayColumn>) -> TimelineHitGeometry {
    TimelineHitGeometry {
        day_columns: columns,
        all_day_area: Some(ScreenRect::new(10, 2, 20, 2)),
        timed_area: ScreenRect::new(10, 4, 20, 8),
        viewport: TimelineViewport {
            start_minute: 8 * 60,
            minutes_per_row: 30,
            rows: 8,
        },
        event_regions: Vec::new(),
    }
}

#[test]
fn maps_a_day_timeline_coordinate_to_a_local_time_slot() {
    let geometry = CalendarHitGeometry::Day(timeline(vec![CalendarDayColumn {
        date: date(10),
        rect: ScreenRect::new(10, 4, 20, 8),
    }]));

    assert_eq!(
        geometry.hit_test(12, 6),
        CalendarHitTarget::TimedSlot {
            date: date(10),
            minute: 9 * 60,
        }
    );
}

#[test]
fn maps_week_columns_without_using_elapsed_time() {
    let geometry = CalendarHitGeometry::Week(timeline(vec![
        CalendarDayColumn {
            date: date(10),
            rect: ScreenRect::new(10, 4, 10, 8),
        },
        CalendarDayColumn {
            date: date(11),
            rect: ScreenRect::new(20, 4, 10, 8),
        },
    ]));

    assert_eq!(
        geometry.hit_test(22, 5),
        CalendarHitTarget::TimedSlot {
            date: date(11),
            minute: 8 * 60 + 30,
        }
    );
}

#[test]
fn maps_all_day_rows_to_calendar_dates() {
    let geometry = CalendarHitGeometry::Week(timeline(vec![CalendarDayColumn {
        date: date(10),
        rect: ScreenRect::new(10, 2, 20, 10),
    }]));

    assert_eq!(
        geometry.hit_test(15, 3),
        CalendarHitTarget::AllDayRow { date: date(10) }
    );
}

#[test]
fn maps_month_cells_to_their_calendar_dates() {
    let geometry = CalendarHitGeometry::Month(MonthHitGeometry {
        cells: vec![
            CalendarMonthCell {
                date: date(1),
                rect: ScreenRect::new(0, 1, 10, 3),
            },
            CalendarMonthCell {
                date: date(2),
                rect: ScreenRect::new(10, 1, 10, 3),
            },
        ],
        event_regions: Vec::new(),
    });

    assert_eq!(
        geometry.hit_test(12, 2),
        CalendarHitTarget::EmptyCalendarCell { date: date(2) }
    );
}

#[test]
fn event_regions_win_over_empty_grid_targets() {
    let geometry = CalendarHitGeometry::Month(MonthHitGeometry {
        cells: vec![CalendarMonthCell {
            date: date(10),
            rect: ScreenRect::new(0, 1, 10, 3),
        }],
        event_regions: vec![CalendarEventRegion {
            event_id: "event-42".into(),
            rect: ScreenRect::new(1, 2, 8, 1),
        }],
    });

    assert_eq!(
        geometry.hit_test(3, 2),
        CalendarHitTarget::ExistingEvent {
            event_id: "event-42".into(),
        }
    );
}

#[test]
fn timeline_hit_testing_prefers_the_visually_topmost_event_region() {
    let geometry = TimelineHitGeometry {
        day_columns: vec![CalendarDayColumn {
            date: date(10),
            rect: ScreenRect::new(10, 4, 20, 8),
        }],
        all_day_area: None,
        timed_area: ScreenRect::new(10, 4, 20, 8),
        viewport: TimelineViewport {
            start_minute: 8 * 60,
            minutes_per_row: 60,
            rows: 8,
        },
        // The renderer stores the timeline geometry in paint order: background first.
        event_regions: vec![
            CalendarEventRegion {
                event_id: "multiday-background".into(),
                rect: ScreenRect::new(10, 4, 20, 8),
            },
            CalendarEventRegion {
                event_id: "short-foreground".into(),
                rect: ScreenRect::new(12, 6, 6, 2),
            },
        ],
    };

    assert_eq!(
        geometry.hit_test(13, 6),
        CalendarHitTarget::ExistingEvent {
            event_id: "short-foreground".into(),
        }
    );
}

#[test]
fn coordinates_outside_calendar_geometry_are_rejected() {
    let geometry = CalendarHitGeometry::Day(timeline(vec![CalendarDayColumn {
        date: date(10),
        rect: ScreenRect::new(10, 4, 20, 8),
    }]));

    assert_eq!(geometry.hit_test(1, 1), CalendarHitTarget::OutsideCalendar);
    assert_eq!(
        geometry.hit_test(12, 20),
        CalendarHitTarget::OutsideCalendar
    );
}

#[test]
fn rect_edges_on_the_right_and_bottom_are_exclusive() {
    let rect = ScreenRect::new(10, 4, 3, 2);
    assert!(rect.contains(10, 4));
    assert!(rect.contains(12, 5));
    assert!(!rect.contains(13, 5));
    assert!(!rect.contains(12, 6));
    assert!(!rect.contains(9, 4));
    assert!(!ScreenRect::new(10, 4, 0, 0).contains(10, 4));
    let corner = ScreenRect::new(u16::MAX - 1, u16::MAX - 1, 10, 10);
    assert!(corner.contains(u16::MAX - 1, u16::MAX - 1));
    assert!(!corner.contains(u16::MAX, u16::MAX));
}

#[test]
fn column_rows_outside_the_all_day_and_timed_areas_hit_nothing() {
    let mut geometry = timeline(vec![CalendarDayColumn {
        date: date(10),
        rect: ScreenRect::new(10, 0, 20, 14),
    }]);
    assert_eq!(geometry.hit_test(15, 0), CalendarHitTarget::OutsideCalendar);
    assert_eq!(
        geometry.hit_test(15, 12),
        CalendarHitTarget::OutsideCalendar
    );
    geometry.all_day_area = None;
    assert_eq!(geometry.hit_test(15, 3), CalendarHitTarget::OutsideCalendar);
    assert_eq!(
        geometry.hit_test(30, 6),
        CalendarHitTarget::OutsideCalendar,
        "x right of the column"
    );
}

#[test]
fn timed_rows_below_the_viewport_hit_nothing() {
    let mut geometry = timeline(vec![CalendarDayColumn {
        date: date(10),
        rect: ScreenRect::new(10, 4, 20, 10),
    }]);
    geometry.timed_area = ScreenRect::new(10, 4, 20, 10);
    assert_eq!(
        geometry.hit_test(15, 11),
        CalendarHitTarget::TimedSlot {
            date: date(10),
            minute: 8 * 60 + 7 * 30,
        }
    );
    assert_eq!(
        geometry.hit_test(15, 12),
        CalendarHitTarget::OutsideCalendar
    );
}

#[test]
fn rows_after_midnight_hit_nothing() {
    let mut geometry = timeline(vec![CalendarDayColumn {
        date: date(10),
        rect: ScreenRect::new(10, 4, 20, 8),
    }]);
    geometry.viewport.start_minute = 23 * 60;
    assert_eq!(
        geometry.hit_test(15, 5),
        CalendarHitTarget::TimedSlot {
            date: date(10),
            minute: 23 * 60 + 30,
        }
    );
    assert_eq!(geometry.hit_test(15, 6), CalendarHitTarget::OutsideCalendar);
    assert_eq!(
        geometry.hit_test(15, 11),
        CalendarHitTarget::OutsideCalendar
    );
}

#[test]
fn the_last_drawn_timeline_event_wins_an_overlap() {
    let mut geometry = timeline(vec![CalendarDayColumn {
        date: date(10),
        rect: ScreenRect::new(10, 4, 20, 8),
    }]);
    geometry.event_regions = vec![
        CalendarEventRegion {
            event_id: "below".into(),
            rect: ScreenRect::new(10, 4, 10, 4),
        },
        CalendarEventRegion {
            event_id: "above".into(),
            rect: ScreenRect::new(12, 5, 10, 4),
        },
    ];
    assert_eq!(
        geometry.hit_test(13, 6),
        CalendarHitTarget::ExistingEvent {
            event_id: "above".into(),
        }
    );
    assert_eq!(
        geometry.hit_test(10, 4),
        CalendarHitTarget::ExistingEvent {
            event_id: "below".into(),
        }
    );
}

#[test]
fn month_coordinates_between_cells_hit_nothing() {
    let geometry = MonthHitGeometry {
        cells: vec![CalendarMonthCell {
            date: date(1),
            rect: ScreenRect::new(0, 1, 10, 3),
        }],
        event_regions: Vec::new(),
    };
    assert_eq!(geometry.hit_test(5, 0), CalendarHitTarget::OutsideCalendar);
    assert_eq!(geometry.hit_test(10, 2), CalendarHitTarget::OutsideCalendar);
}

#[test]
fn a_year_cell_gives_its_date_and_no_day_cell_date() {
    let geometry = CalendarHitGeometry::Year(YearHitGeometry {
        cells: vec![CalendarMonthCell {
            date: date(14),
            rect: ScreenRect::new(4, 3, 3, 1),
        }],
    });
    assert_eq!(
        geometry.hit_test(5, 3),
        CalendarHitTarget::EmptyCalendarCell { date: date(14) }
    );
    assert_eq!(geometry.drop_hit_test(5, 3), geometry.hit_test(5, 3));
    assert_eq!(geometry.hit_test(7, 3), CalendarHitTarget::OutsideCalendar);
    assert_eq!(geometry.day_cell_date(5, 3), None);
}
