# agendr todo

## Handoff

- Date: 2026-11-16
- Commit: 5a77af2
- Done: the catch-up of 16 November 2026. Commit 5a77af2 holds the Calendar Manager Help fix
  and an STE rewrite of the comments and the docs. The rewrite changes no code. It keeps every
  code token and every number in the docs.
- Open (agent): no code item.
- Open (user): commit this todo update. The decisions under "Decisions of the maintainer" stay
  open.
- Health: `just check` passes with 1146 tests. No open finding. `cargo deny` warns about two
  `syn` versions. No live worker.

This file lists the open work. When an item works, tick it. If an item fails, write the problem
under it. The closed work is in the git history.

The review of 11 November 2026 (night) found these items. When you tick every item, the list
ends. Do not add items from a new coverage or review pass without a stop rule.

## State at the review

- `just check` passes: 1145 tests, clippy, rustfmt, swift-lint, rustdoc and cargo deny.
- Coverage: 98.1 % of the regions and 99.1 % of the lines. Every file is above 90 % of the lines.
  The rule stays: each change keeps the total at 97 % or more.
- The performance audit with 10,000 cached events draws a seven-day frame in 6 ms.
- An independent review of the commits 5a00ab5 to 82673a1 found no bug and no rule violation.
- The dependencies are up to date (`just outdated`).

## Code

- [x] The Help in the Calendar Manager drew the calendar grid behind the popup. The draw, the
      viewport sync and the `FrameView` read only the top of the modal stack. Fixed on
      12 November 2026: `App::in_calendar_manager` looks through the stack. A unit test and the
      snapshot `calendar_manager_help_120x40` pin it.

## The input rewrite

The brief is `docs/input-rewrite.md`. The maintainer decided the open points on 19 November
2026. Steps 1 to 3 run as herdr workers in auto mode. Steps 4 to 6 run one after the other.

- [ ] 1. The parser: German and English phrases in `src/insert_line/` (worker `input-parser`).
- [ ] 2. The default calendar: protocol v3, `CalendarInfo::is_default`, cache schema v4,
      `App::default_calendar()` (worker `input-default-calendar`).
- [ ] 3. `TextField` and the external editor as standalone modules (worker `input-text-field`).
- [ ] 4. The text field in every input, with `Ctrl-G`.
- [ ] 5. The insert line: no preview, `Enter` opens the editor, `Ctrl-S` saves.
- [ ] 6. The removal of the Details: the read-only editor, `Enter` opens the editor.
- [ ] After the steps: `docs/keybindings.md`, the Help and `AGENTS.md` (protocol v3, schema v4,
      the new files, the Details rows).

## tuilibr

The shared crate of schnattr, youtr, phewr and agendr is `~/Projects/dev/tuilibr`. Its plan is
`tuilibr/docs/plan.md`, and the schnattr session orchestrates it. The agendr steps come after
the maintainer commits tuilibr and schnattr. Until then, agendr takes no dependency on it.

- [ ] Fill `tuilibr::frame::BarView` from the agendr state in place of `draw_footer`: the mode
      block as `ModeView`, NEXT as `left`, the message line as `middle`, zoom and date as
      `right`, the clock as `time`, the backend state as `icons`. The expiry and the priority of
      the message stay in `src/app/status.rs`. Compare a snapshot with the schnattr bar.
- [ ] Draw the Help body into the inner rect of `tuilibr::frame::help_box`. The scroll stays in
      agendr. A scroll in `HelpView` comes only when a second app needs it.
- [ ] Move `src/text_field.rs` to `tuilibr/src/text_field.rs` as pure code motion. schnattr
      switches its `compose.rs` to it in phase 4 of its plan.
- The confirm box, the form rows, the modal stack and the key maps stay in agendr. schnattr has no
  popup dialog.

## Decisions of the maintainer

- [x] The rewrite of the overlays, the input fields and the modes has no plan document. Done on
      19 November 2026: `docs/input-rewrite.md` holds the scope and the order.
- [ ] RustSec marked `chrono` (RUSTSEC-2026-0543) and `chrono-tz` (RUSTSEC-2026-0555) as
      unmaintained on 19 November 2026. `cargo deny` failed, so `deny.toml` now ignores both
      advisories with the reason. Decide on the replacement (`jiff` is the candidate) or keep
      chrono. Every module that handles a date reads chrono, so this is a large change.
- [ ] `cargo deny` warns about two `syn` versions. `syn` 2 comes from `tracing-attributes`,
      `strum` and `derive_more`, `syn` 3 from `clap`, `async-trait` and `futures`. This is
      transitive and build-time only. Take no action until the upstream crates move.
- [x] The repository holds 27 MiB of loose objects, mostly the deleted `dist/` blobs. `git gc`
      packs them. Done before 12 November 2026: 4 loose objects, 13 MiB in two packs.
