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

- [x] 1. The parser: German and English phrases in `src/insert_line/`. Merged on 19 November
      2026 as 361ebad with a corpus of 142 rows (`src/insert_line/tests/corpus.rs`).
- [x] 2. The default calendar: protocol v3, `CalendarInfo::is_default`, cache schema v4,
      `App::default_calendar()`. Merged on 19 November 2026 as 5b89f3d. The Calendar Manager
      shows `default` on the row.
- [x] 3. `TextField` and the external editor as standalone modules. Merged on 19 November 2026
      as d23b532: `src/text_field.rs`, `src/external_editor.rs`, `TerminalSession::suspend` and
      `resume`.
- [x] 4. The text field in every input, with `Ctrl-G`. Merged on 19 November 2026: one key map
      in `src/app/text_input.rs`, the terminal cursor in every field, `Ctrl-G` through the event
      loop, SIGINT and SIGQUIT end agendr like `q`, the helper in its own process group.
- [x] 5. The insert line: no preview, `Enter` opens the editor, `Ctrl-S` saves. Merged on
      19 November 2026 as 8ef56dc.
- [x] 6. The removal of the Details: the read-only editor (`VIEW`), `Enter` opens the editor.
      Merged on 19 November 2026. Open from the report: the editable editor caps a long
      attendee list with a count row, only `VIEW` shows the full list. An open `VIEW` stays
      open when a refresh removes its event. `VIEW` binds no `Home` or `End`.
- [ ] After the steps: `docs/keybindings.md`, the Help and `AGENTS.md` (protocol v3, schema v4,
      the new files, the Details rows).

## tuilibr

The shared crate of schnattr, youtr, phewr and agendr is `~/Projects/dev/tuilibr`. Its plan is
`tuilibr/docs/plan.md`, and the schnattr session orchestrates it. The maintainer committed
tuilibr as 1840c09 on 19 November 2026, so the agendr steps can start. They run one after the
other, after step 6 of the input rewrite, because the bar changes every snapshot. The symlink
`~/.herdr/worktrees/agendr/tuilibr` exists.

The decisions of tuilibr-82 (19 November 2026) are in `tuilibr/docs/plan.md`, phase 4.

- [ ] Add `tuilibr = { path = "../tuilibr" }` and `allow-wildcard-paths = true` under `[bans]` in
      `deny.toml`. A herdr worktree needs the symlink `~/.herdr/worktrees/agendr/tuilibr` to
      `~/Projects/dev/tuilibr`.
- [ ] Fill `tuilibr::frame::BarView` from the agendr state in place of `draw_footer`: the mode
      block as `ModeView`, NEXT as `left` (one span, `current = 0`), the message line as
      `middle[0]` with its style, zoom and date as `right`, the clock as `time`, the backend
      state as `icons`. A long middle drops the zoom first, then the date. The time and the
      icons always stay. The expiry and the priority stay in `src/app/status.rs`. The snapshot
      stays in agendr. tuilibr adds a `TestBackend` test of this shape.
- [ ] Phase 4a of the maintainer: every dialog of agendr takes the crate box
      `tuilibr::frame::dialog_box(frame, area, title, (width, height), hint) -> Rect` (the
      renamed `help_box`). agendr draws its body into the returned inner rect: the confirm
      question with its answers, the label and value rows of a form, the scrolled Help. The
      agendr helpers `popup_block`, `centered`, `centered_fixed` and `popup_padding` go. The
      Modal stack, the form logic and the confirm logic stay in agendr.
- [ ] Draw the Help through `dialog_box` with an own `Paragraph` and `.scroll((offset, 0))`.
      The lines come from `frame::section_lines(sections, key_width)`, the total for the clamp
      from `frame::column_rows(sections)`. `section_lines` and the rename are in the tuilibr
      working tree, uncommitted. No scroll in `HelpView` until a second app scrolls it.
- [ ] Move `src/text_field.rs` to `tuilibr/src/text_field.rs` as pure code motion. The review
      criteria of tuilibr: a one-line doc on every pub item, no `unwrap`, the cursor is a char
      index, `visible(width)` measures cells with `frame::display_width`, the word rule is named,
      functions under 150 lines. Run `cargo clippy --all-targets -- -D warnings` in tuilibr after
      the move. Send the review request to the tuilibr session, then tell the schnattr session.
      tuilibr-82 accepted the file as it is: whitespace word bounds and a per-char width. The
      doc comment of `visible` must name the known limit: a grapheme cluster such as ❤️ counts
      one cell per char, and the terminal draws two. Graphemes come with the multi-line step.
- [ ] Later, with the schnattr switch of `compose.rs`: `draw_text_field(frame, area, &TextField,
      style)` in tuilibr sets the cursor. Multi-line comes after that.
- No crossterm in tuilibr: the key map stays in each app. The confirm box, the form rows, the
  modal stack stay in agendr. A shared confirm is a candidate for a later step of phase 4.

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
