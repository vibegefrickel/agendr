# agendr todo

This file lists the open work. Tick an item when it works. If an item fails, write the problem
under it. The closed work is in `CHANGELOG.md` and in the git history.

The review of 11 November 2026 found these items. The list ends when every item is ticked.
Do not add items from a new coverage or review pass without a stop rule.

## Code

- [x] Clamp the selected row of the search after a refresh. Merged on 11 November 2026.
- [ ] Keep the selected search result by event id across a refresh. The clamp keeps the row
      index. If a snapshot removes a match above the row, the highlight moves to another event.
- [x] Fix the Year minimum height by one row. Merged on 11 November 2026. The width moved from
      72 to 68 columns too, because the rule now reads the layout. No snapshot renders the Year
      at the new minimum (a 70x35 terminal). Add one if the tight Year needs a pin.
- [x] Put the Month day grid and its cell buckets into `FrameView`. Merged on 11 November 2026.
- [x] Hold the painted runs per day in `TimelineLayout`. Merged on 11 November 2026. The shared
      frame path is 2 times faster. The test wrappers `draw` and `calendar_hit_geometry` build
      their own view and paint the runs again, so the recomputing path of the audit is slower.
- [x] Small cleanups: `next_month`, the `as` cast in `move_selection`, the closure names.
- [x] Update the dependencies: rusqlite 0.42, toml 1.2.1 and uuid 1.29.2. `just check` passes.

## Decisions of the maintainer

- [x] The `dist/` blobs stay in the history. Decided on 11 November 2026: no rewrite, no force
      push. The deletion of the eight files goes into the next commit.
- [x] Pick a version. `Cargo.toml` says `0.1.0-beta.1` since 11 November 2026.
- [x] Run `just hooks` in this clone. The hook is the one of schnattr.
