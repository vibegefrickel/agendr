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

## Follow-ups from the review of 2026-11-07

Each item is a cleanup without a behavior change.

- [ ] `raise_selected` (`src/layout/timeline/runs.rs`) has no unit test next to the code. Add
      one with two runs of one event that asserts one full-width run with the top of the first
      and the bottom of the last run.

## Follow-ups from the tidy pass (2026-11-05)

Each item is a refactor or a small cleanup without a behavior change. Every snapshot stays
unchanged.

- [ ] One `visible_events()` and one `TimelineLayout` per frame. `sync_timeline_viewport` and
      `draw` both compute them. A frame cache in `App` removes the second computation.
- [ ] `drag_preview()` runs two times per frame during a drag. One call per frame is enough.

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
