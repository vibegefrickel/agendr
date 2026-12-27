# agendr todo

## Handoff

- Date: 2026-12-28
- Commit: da5ecbb
- Done: the whole-repo audit of 27 December 2026 and its fixes, in four worker merges.
  - 15e4d75 drops `uuid` and an unused ratatui feature.
  - 1e5982a fixes the write path: the URL, the zone undo, the 00:00 all-day switch, the repeat
    end, the access check and the store reset.
  - 21b2c0a fixes the sync: the quit drain, the cache revision for a second process, the
    recovery refresh, the range coalescing and the toggle overlay.
  - c4ec45d removes `debug-events`, the range logs, five config keys and `cache prune`/`vacuum`.
    The net change is -2,594 lines.
  - The docs follow in 93f1226, 84e3b6d, bfbc981, c9c7ffa and da5ecbb.
- Open (agent): nothing.
- Open (user): run `just live-test` for the audits of 7 December 2026 and 27 December 2026.
  Fix the Homebrew symlink `/opt/homebrew/bin/rex`. It points to an old Rex CLI without
  `rex send --submit`, so the rextrees scripts need `REX_BIN` until then.
- Health: `just check` passes with 1349 tests and 4 skipped. A review of the batch found no
  code problem. No live worker.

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

The maintainer decided the open points on 19 November 2026. The brief was
`docs/input-rewrite.md`. It went on 7 December 2026, and `docs/keybindings.md` holds the grammar. Steps 1 to 3 run as rextrees workers in auto mode. Steps 4 to 6 run one after the other.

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
- [x] After the steps: `docs/keybindings.md`, the Help and `AGENTS.md` (protocol v3, schema v4,
      the new files, the Details rows). Done with the doc commit of each merge.

## tuilibr

The shared crate of schnattr, youtr, phewr and agendr is `~/Projects/dev/tuilibr`. Its plan is
`tuilibr/docs/plan.md`, and the schnattr session orchestrates it. The maintainer committed
tuilibr as 1840c09 on 19 November 2026, so the agendr steps can start. They run one after the
other, after step 6 of the input rewrite, because the bar changes every snapshot. The symlink
`~/.worktrees/agendr/tuilibr` exists.

The decisions of tuilibr-82 (19 November 2026) are in `tuilibr/docs/plan.md`, phase 4.

- [x] Add `tuilibr = { path = "../tuilibr" }` and `allow-wildcard-paths = true` under `[bans]` in
      `deny.toml`. Done on 19 November 2026 with the bar.
- [x] Fill `tuilibr::frame::BarView` from the agendr state in place of `draw_footer`. Merged on
      19 November 2026: the footer is one row, the message line is gone, the message sits in the
      middle, NEXT gives way while a message or a query shows, the query echo comes first.
- [x] Merged on 19 November 2026 as 9758a96. Phase 4a of the maintainer: every dialog of agendr takes the crate box
      `tuilibr::frame::dialog_box(frame, area, title, (width, height), hint) -> Rect` (the
      renamed `help_box`). agendr draws its body into the returned inner rect: the confirm
      question with its answers, the label and value rows of a form, the scrolled Help. The
      agendr helpers `popup_block`, `centered`, `centered_fixed` and `popup_padding` go. The
      Modal stack, the form logic and the confirm logic stay in agendr.
- [x] Done with 9758a96. Draw the Help through `dialog_box` with an own `Paragraph` and `.scroll((offset, 0))`.
      The lines come from `frame::section_lines(sections, key_width)`, the total for the clamp
      from `frame::column_rows(sections)`. `section_lines` and the rename are in the tuilibr
      working tree, uncommitted. No scroll in `HelpView` until a second app scrolls it.
- [x] Done: tuilibr ff0396f holds the file, agendr 94e9522 imports it. The file is in the tuilibr working tree since 19 November 2026, and the tuilibr session
      accepted it (three doc sentences changed so that no comment names an app). The maintainer
      commits tuilibr: `text_field: the one-line text input moves from agendr as code motion`.
      After that commit, an agendr worker imports `tuilibr::text_field::TextField` and deletes
      `src/text_field.rs`. Note from the review: `PartialEq` on `TextField` compares the scroll
      window too, so two fields with the same text compare unequal after one `scroll_into_view`.
      Move `src/text_field.rs` to `tuilibr/src/text_field.rs` as pure code motion. The review
      criteria of tuilibr: a one-line doc on every pub item, no `unwrap`, the cursor is a char
      index, `visible(width)` measures cells with `frame::display_width`, the word rule is named,
      functions under 150 lines. Run `cargo clippy --all-targets -- -D warnings` in tuilibr after
      the move. Send the review request to the tuilibr session, then tell the schnattr session.
      tuilibr-82 accepted the file as it is: whitespace word bounds and a per-char width. The
      doc comment of `visible` must name the known limit: a grapheme cluster such as ❤️ counts
      one cell per char, and the terminal draws two. Graphemes come with the multi-line step.
- [x] Merged on 19 November 2026 as c273834. TextField step 2 of tuilibr (`tuilibr/docs/plan.md`, phase 4, "Step 2"), agreed on
      19 November 2026: the crate gets `insert_text`, `insert_newline`, `move_up`, `move_down`,
      `wrap(width)`, grapheme steps, `text_field::keys::edit_for_key(&KeyEvent) -> Option<Edit>`
      with `TextField::apply(Edit)`, and `frame::draw_text_field(frame, area, &TextFieldView)`
      with `Rows::One` or `Rows::Wrapped`. agendr then: the Notes field of the editable editor
      becomes a wrapped box of three rows, every other field stays one row with `⏎`, the key
      table tests and the `InputRow::line` tests move into the crate, `src/app/text_input.rs`
      keeps the mode-key precedence, the `Ctrl-G` request and `focused_text_field`. `Edit::Up`
      and `Down` do nothing in a one-row field. Also from the maintainer: `Ctrl-G` opens the
      editor with the text in insert mode and the cursor at the end (`insert_mode_arguments` adds
      `+` and `+startinsert!` for a vim). `src/external_editor.rs` moved into the crate as
      `tuilibr::text_field::editor` (`edit_text`, `edit_text_with`, `editor_command`,
      `EditorError`, `finish_text`), so the agendr file and its tests go, `is_editor_key` goes
      (`edit_for_key` gives `Edit::OpenEditor`), `InputRow` goes in favour of `Rows::One`, and
      `thiserror` and `uuid` stay only if another agendr part uses them. tuilibr e38b3c2 holds the
      step. The worker `agendr-text-field-step2` runs since 19 November 2026. It also adds the two
      clippy lints of the tuilibr union that agendr lacks: `cognitive_complexity` and
      `tests_outside_test_module`, and the clippy hits of Rust 1.100 (`map_or_default`,
      `redundant_clone`), which make `just check` red on main since 19 November 2026, 11:22.
- [x] Done with 9758a96. After the tuilibr commit with the `pictures` feature: `tuilibr = { path = "../tuilibr",
      default-features = false }` in `Cargo.toml`. Remove `BSD-2-Clause` and `BSD-3-Clause` from
      `deny.toml`. The three duplicate warnings (`lru`, `miniz_oxide`, `moxcms`) go with it. The
      same commit brings `frame::dialog_rect`: delete the copy `src/ui/text/dialog.rs` and call
      the crate function.
- [x] Done with 94e9522. Phase 4b came one day early, on 19 November 2026: tuilibr changed `Section` to `Section<'a>`
      and added `BarText::keep_end` and `frame::truncate_start`. The worker `tuilibr-accent` takes
      the agendr call sites in its round: `&[Section<'static>]` for the consts in
      `src/ui/modals/help.rs`, and `keep_end` on each `BarText` literal in
      `src/ui/chrome/status_bar.rs` (`true` for the query echo in `middle[0]`, `false` elsewhere).
      Then the query echo keeps its end (`…long query`).
- [x] Merged on 19 November 2026 as 94e9522. Phase 4c, the final decision of the maintainer (19 November 2026): the highlight of
      everything active is `frame::accent()`, a `const fn` that returns `Color::White`, with the
      black of the palette as the text on it. No knob, no `TUI_ACCENT`. The rule for every app: an
      active highlight goes through `frame::selection()`, `unfocused_selection()`, `pill()`,
      `selected_pill()` or `accent()`, never through an own colour literal. Content colours stay
      agendr's: the today shade, the mode block colours, the calendar colours. The worker checks
      the footer, the dialogs, the Calendar Manager and the form rows for a literal that means
      "active", updates the snapshots after the tuilibr commit, runs `just check` and the
      orchestrator reports the test count to the schnattr session. The brief is
      `~/.local/state/rextrees/briefs/agendr-tuilibr-accent.md`.
- [x] Phase 4 step 1 of tuilibr: `tuilibr::terminal::Session` replaces `src/terminal_session.rs`.
      `Session::enter(Modes { mouse: true, ..Modes::default() })`, `session.suspend()` before the
      external editor and `session.resume()` after it, then
      `terminal::repaint_on_next_draw(&mut terminal)`, `session.restore()` or the drop at the end.
      The session owns no `Terminal`: agendr builds `Terminal::new(CrosstermBackend::new(stdout))`
      after `enter`. The mouse modes are 1000, 1002 and 1006 without 1003: agendr needs no plain
      pointer move. `terminal::install_panic_hook(modes)` is available. `src/external_editor.rs`
      stays in agendr. Merged on 19 November 2026 as cffaa1f.
- [x] Merged on 19 November 2026 as 14ae125 (and into the omnibox with fad65c9). Step 3 of phase 4, the shared question, agreed on 19 November 2026: the three confirm boxes
      of agendr (`draw_discard_confirm`, `draw_delete`, `draw_recurring_scope`) move into the
      status row through `tuilibr::frame::QuestionView { text, answers: &[(char, &str)], cancel }`,
      `draw_question` and `question_answer(&KeyEvent, &QuestionView) -> Option<Choice>`. Only the
      answer keys and Esc answer, every other key leaves the question open, and Enter answers
      nothing. The discard question is `[('y', "save"), ('n', "discard")]`, the scope chooser
      `[('1', "this occurrence"), ('2', "this and future")]`. One worker after the maintainer
      commits the step and after the jiff worker merges. The step is in the tuilibr working tree
      since 19 November 2026. Brief: `~/.local/state/rextrees/briefs/agendr-question.md`.
      agendr has no layout toggle: the Calendar Manager stays maximal, with no `layout` key and
      no `B` (decision of 19 November 2026).
- [x] Merged on 19 November 2026 as fad65c9. The omnibox (tuilibr 80054da, `frame::OmniboxView`, `draw_omnibox`): the footer of agendr
      gets the bar row and the omnibox row, as schnattr has it. The omnibox shows the question,
      the typed line (the insert line, the search, the palette, the date jump move out of their
      popups) or the message. One worker after the question worker. Brief:
      `~/.local/state/rextrees/briefs/agendr-omnibox.md`.
- No crossterm in tuilibr: the key map stays in each app. The confirm box, the form rows, the
  modal stack stay in agendr. A shared confirm is a candidate for a later step of phase 4.

## The Calendar Manager

The maintainer decided on 19 November 2026: the calendar sidebar and the calendar details popup
go. One Calendar Manager takes both roles. `m` opens it. It uses the tuilibr two-pane layout:
the calendar list at the left, where `Space` and `Enter` show or hide a calendar, and the
details of the selected calendar at the right, where the name and the color are editable in
place. The create form and the delete confirmation stay as popups.

- [x] Built as the worker `calendar-manager`. Merged on 19 November 2026 as ae26ebe. The
      Color row cycles the twelve theme hues (the choice of the maintainer in the pane). The
      fixture `dense_day_app` has a fixed clock now, so `just check` no longer fails around 09:00.

## Audit of 7 December 2026

The review of 3cfb460 left these items. When you tick every item, the list ends.

- [x] The duplicate of an event with a `mailto:` URL fails to save. The duplicate form sets
      `opened_text = None` (`src/app/event_form/mod.rs:387`), so the URL check does not see
      the source URL. Keep the source URL for the check, and add a case to
      `an_unchanged_url_without_slashes_saves_and_a_typed_one_fails`. Fixed on 7 December
      2026: the copy keeps the source URL in `opened_text`.
- [x] The startup reads the whole cache twice: once in `Cache::open_with_recovery` and once in
      `run_tui`. Fixed on 7 December 2026: `Cache::open_with_snapshot` gives the snapshot that
      the open read.
- [ ] Run `just live-test` (user, needs Calendar access) for three fixes that only the self-test
      covers: email and sound alarms stay protected, a write writes only changed texts, and a
      timed-out write refreshes.

## Audit of 7 December 2026 (afternoon)

A second whole-repo audit found 20 items. The fixes are uncommitted. Each fix has a regression
test that failed without the fix. When you tick every item, the list ends.

- [ ] Run `just live-test` (user, needs Calendar access) for the new case
      `all_day_event_moves_to_the_requested_dates`. Before the fix, a move of an all-day event
      added one day in memory. Only the helper self-test proves the fix.

## Audit of 27 December 2026

A whole-repo audit found 16 items and 5 smaller ones. Four workers fixed them: 15e4d75 (uuid
and the ratatui feature), 1e5982a (the write path), 21b2c0a (the sync and the quit path) and
c4ec45d (the lean removals, -2,594 lines net). When you tick every item, the list ends.

- [ ] Run `just live-test` (user, needs Calendar access) for the helper changes of 1e5982a: a URL
      text that Foundation cannot read fails the save, the event writes check the access, and a
      failed request resets the store. Only the helper self-test proves them.
- [x] The own pointer types stay (audit item 7). The maintainer decided on 28 December 2026: no
      move to the crossterm types.
- [x] The merge of the three success paths in `src/app/worker/event_change.rs` stays undone. The
      update path runs `report_unread_slot` between the success update and the refresh.

## Docs

The deslop of 7 December 2026 found these stale facts. When you tick every item, the list ends.

- [x] `README.md` names a calendar sidebar. agendr has none. Fixed on 7 December 2026.
- [x] `README.md`, section "Insert line": `Enter` saves and `Ctrl-E` opens the editor. The code
      and `docs/keybindings.md` say that `Enter` opens the editor and `Ctrl-S` saves. Fixed on
      7 December 2026, with the grammar and the examples of `docs/keybindings.md`.
- [x] `README.md`, section "Event editor": the rule table uses `weekly:1:MO,WE,FR`. That syntax
      does not exist in `src`. Fixed on 7 December 2026: the README names the repeat rows.
- [x] `docs/input-rewrite.md` is the brief of a finished plan with stale facts (the palette,
      `src/text_field.rs`, no 12-hour shapes). Decide: delete it, or move the grammar to
      `docs/keybindings.md`. Deleted on 7 December 2026 (decision of the maintainer).
- [x] `tests/performance_audit.rs:6` gives the command without `--release`. AGENTS.md gives it
      with `--release`. Fixed on 7 December 2026.

## Flaky tests

- [x] Fixed on 20 November 2026 (93152ef): the event loop applies a waiting worker update before a
      key, takes the stale input wake-up after the editor, and draws each frame between the DEC
      2026 marks. 0 failures in 50 PTY runs under load, before 5 to 10. The failing test was
      `tui_changes_a_calendar_color_in_the_manager_through_a_pseudo_terminal`. It timed out after
      10 s in some full runs and passed alone. The nextest `ci` profile no longer retries the PTY
      tests, so a new flaky test fails at once.

## Decisions of the maintainer

- [x] The rewrite of the overlays, the input fields and the modes has no plan document. Done on
      19 November 2026: `docs/input-rewrite.md` holds the scope and the order.
- [x] RustSec marked `chrono` (RUSTSEC-2026-0543) and `chrono-tz` (RUSTSEC-2026-0555) as
      unmaintained on 19 November 2026. Decided on 19 November 2026: move to `jiff` 1, like youtr
      and phewr. The worker `agendr-jiff` does it as a pure refactor with three invariants: no
      snapshot change, the cache strings byte-identical, the IPC wire format byte-identical.
- [x] Closed on 19 November 2026: `deny.toml` skips `syn` 2 with the owner named. `cargo deny` warns about two `syn` versions. `syn` 2 comes from `tracing-attributes`,
      `strum` and `derive_more`, `syn` 3 from `clap`, `async-trait` and `futures`. This is
      transitive and build-time only. Take no action until the upstream crates move.
- [x] The repository holds 27 MiB of loose objects, mostly the deleted `dist/` blobs. `git gc`
      packs them. Done before 12 November 2026: 4 loose objects, 13 MiB in two packs.
