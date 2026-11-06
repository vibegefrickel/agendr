# agendr todo

This file lists the open work. Tick an item when it works. If an item fails, write the problem
under it. The closed work is in `CHANGELOG.md` and in the git history. The zoom work and its
decisions are in `docs/zoom-plan.md`.

## Open bugs

- [ ] The grab offset of a multi-day all-day drag in the time grids is 0 (`grab_offset_days`
      reads only `EmptyCalendarCell`). A drag by the last day of a three-day event lands wrong.
- [ ] A selected all-day event hides the details of every timed box
      (`src/ui/timeline/events.rs`, `selection`). The flag is true for any selected event, also
      for an all-day event or an event in the other Fortnight grid. Only a selected timed box
      must hide the times, the location and the notes of the other boxes. Needs a test.
- [ ] `j` and `k` in the Fortnight use the Month cell order, not the screen order
      (`active_date_event_order` in `src/app/selection.rs`). The Fortnight is a time grid, so
      the all-day lanes come first, then the timed events. A timed event from 22:00 to 02:00
      comes before the all-day event of its day. Use the `Zoom::Days(_)` branch for the
      Fortnight too. Needs a test, like the `Zoom::Days` test in `src/ui/timeline/tests/grid.rs`.

## Follow-ups from the review of 2026-11-07

Each item is a cleanup without a behavior change.

- [ ] `src/ui/month.rs`: `draw_month_cell` returns early for a day outside the month, so
      `cell_in_window` is always true for a drawn cell. Remove it and the muted branches of
      `draw_collapsed_cell` and `draw_cell_date`.
- [ ] `src/ui/month.rs`: `month_event_line` calls `event_color` per event row. A renderer builds
      one `CalendarColors` per draw. Pass the map of the draw in.
- [ ] The first day of the active month is computed three times (`src/layout/month.rs`,
      `src/app/navigation.rs` two times). One `App::active_month_start()` serves all.
- [ ] `view_date_range` and `visible_events` still cover 42 days from the Month grid start, but
      the grid draws 4 to 6 weeks. Limit the range to the drawn weeks.
- [ ] `src/ui/calendar_colors.rs`: the test constant `STATUS_SLOTS` repeats `LAST_SLOTS`. Use
      `super::LAST_SLOTS`.
- [ ] `raise_selected` (`src/layout/timeline/runs.rs`) has no unit test next to the code. Add
      one with two runs of one event that asserts one full-width run with the top of the first
      and the bottom of the last run.
- [ ] `drawn_day_events` in `src/app/tests/zoom.rs` repeats the formula of the implementation.
      Make sure that the fixture holds a pair of events whose cell order differs from the start
      order, or assert on the buffer positions.
- [ ] Two comments are passive: `src/app/selection.rs` ("is skipped") and `src/ui/month.rs`
      ("is closed on all four sides"). Rewrite them in the active voice.

## Follow-ups from the tidy pass (2026-11-05)

Each item is a refactor or a small cleanup without a behavior change. Every snapshot stays
unchanged.

- [ ] One `visible_events()` and one `TimelineLayout` per frame. `sync_timeline_viewport` and
      `draw` both compute them. A frame cache in `App` removes the second computation.
- [ ] The search list filters and sorts on every frame while the search is open
      (`src/ui/modals/query_lists.rs`). A result list in the `Modal::Search` state that changes
      only with the query removes that work.
- [ ] `drag_preview()` runs two times per frame during a drag. One call per frame is enough.
- [ ] Move `SelectionContext` from `src/app/mod.rs` to `src/app/selection.rs`.

## Decisions for the maintainer

- [ ] The key hint constants `event_action_hint` and `FORM_HINT` in `src/ui/key_hints.rs`
      disagree with the literal hints of the Details and the form popups. Decide the text.
- [ ] `docs/keybindings.md` holds upstream prose about the internals (the action dispatch, the
      drag session, the undo foundation, the hit testing). Decide: move it to `AGENTS.md` or
      delete it, so that the file lists only the keys and the user-facing behavior.
- [ ] `docs/zoom-plan.md` is complete. Its concept section still describes the Month as six
      weeks of mini agenda cells. Decide: delete the file, or keep it as the design record with
      a note that the Month and the event boxes changed after the plan.

## Release

- [ ] Before the first release: create `webgefrickel/agendr` on Codeberg, clone
      `homebrew-tap` next to this repository, and run `just render` once more.
      Postponed: the first release comes in Q1 2027 at the earliest (decided 2026-11-03).
      Until then, the maintainer only pushes the source to Codeberg for the dotfiles
      install.
