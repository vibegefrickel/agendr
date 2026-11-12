# agendr todo

## Handoff

- Date: 2026-11-12
- Commit: 52b013a
- Done: the catch-up of 12 November 2026. An independent review of the commits 7c76f5d to
  52b013a found one issue: the Help above the Calendar Manager drew the calendar grid. Fixed
  with `App::in_calendar_manager`, a unit test and a snapshot. `just check` passes with 1146
  tests.
- Open (agent): no code item.
- Open (user): commit the fix and this todo update. The decisions under "Decisions of the
  maintainer" stay open.
- Health: `just check` passes. No open finding. `cargo deny` warns about two `syn` versions.
  No live worker.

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

## Decisions of the maintainer

- [ ] The rewrite of the overlays, the input fields and the modes has no plan document. Write a
      brief with the scope and the order, or ask for one. Until then, no worker polishes a popup
      or a form.
- [ ] `cargo deny` warns about two `syn` versions. `syn` 2 comes from `tracing-attributes`,
      `strum` and `derive_more`, `syn` 3 from `clap`, `async-trait` and `futures`. This is
      transitive and build-time only. Take no action until the upstream crates move.
- [x] The repository holds 27 MiB of loose objects, mostly the deleted `dist/` blobs. `git gc`
      packs them. Done before 12 November 2026: 4 loose objects, 13 MiB in two packs.
