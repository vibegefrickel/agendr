# agendr todo

This file lists the open work. Tick an item when it works. If an item fails, write the problem
under it. The closed work is in `CHANGELOG.md` and in the git history.

## Follow-ups from the tidy pass (2026-11-05)

Each item is a refactor or a small cleanup without a behavior change. Every snapshot stays
unchanged.

- [ ] The Agenda re-anchor in `sync_viewport` (`src/ui/mod.rs`) filters the visible events once
      while the Calendar Manager is open over the Agenda, although no reader needs them. Check
      `is_calendar_manager()` there, with a test case of the Manager over the Agenda.
- [ ] The Agenda draw (`src/ui/agenda.rs`, `src/layout/agenda.rs`) and the Month draw (through
      `selected_event_ref()`) still compute `visible_events()` on their own. Let them read
      `FrameView::events` of the frame.

## Release

- [ ] Before the first release: create `webgefrickel/agendr` on Codeberg, clone
      `homebrew-tap` next to this repository, and run `just render` once more.
      Postponed: the first release comes in Q1 2027 at the earliest (decided 2026-11-03).
      Until then, the maintainer only pushes the source to Codeberg for the dotfiles
      install.
