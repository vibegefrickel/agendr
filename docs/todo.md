# agendr todo

This file lists the open work. Tick an item when it works. If an item fails, write the problem
under it. The closed work is in the git history.

The review of 11 November 2026 (night) found these items. The list ends when every item is
ticked. Do not add items from a new coverage or review pass without a stop rule.

## State at the review

- `just check` passes: 1147 tests, clippy, rustfmt, swift-lint, rustdoc and cargo deny.
- Coverage: 98.1 % of the regions and 99.1 % of the lines. Every file is above 90 % of the lines.
  The rule stays: each change keeps the total at 97 % or more.
- The performance audit with 10,000 cached events draws a seven-day frame in 6 ms.
- An independent review of the commits 5a00ab5 to 82673a1 found no bug and no rule violation.
- The dependencies are up to date (`just outdated`).

## Code

- [x] Rewrite `docs/keybindings.md` in Simplified Technical English. Done on 11 November 2026.
      The repeated rows are gone, the words follow the Help popup, and the Details, the event
      editor, the sidebar focus and the calendar forms have their own key tables.

## Decisions of the maintainer

- [ ] Commit the pending edits: `CHANGELOG.md` keeps only the upstream history, `README.md`
      points to it, `docs/todo.md` is this list, and `src/app/test_support.rs` loses two tests
      that tested only test helpers.
- [ ] The rewrite of the overlays, the input fields and the modes has no plan document. Write a
      brief with the scope and the order, or ask for one. Until then, no worker polishes a popup
      or a form.
- [ ] `cargo deny` warns about two `syn` versions. `syn` 2 comes from `tracing-attributes`,
      `strum` and `derive_more`, `syn` 3 from `clap`, `async-trait` and `futures`. This is
      transitive and build-time only. No action until the upstream crates move.
- [ ] The repository holds 27 MiB of loose objects, mostly the deleted `dist/` blobs. `git gc`
      packs them. This is optional and changes no history.
