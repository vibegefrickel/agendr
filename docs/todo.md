# agendr todo

This file lists the open work. Tick an item when it works. If an item fails, write the problem
under it.

## Zoom (`docs/zoom-plan.md`)

- [x] Phase 1: the zoom replaces the views. Merged on 2026-11-05.
- [x] Phase 2: merged on 2026-11-05.
  - [x] The mini agenda cells of the Fortnight and the Month.
  - [x] The Year level.
  - [x] The centered one-day Agenda.
  - [x] The insert line.
- [x] Phase 3: Quick Add removal, `a` opens the insert line. Merged on 2026-11-05.
- [x] The Year spread, the stacked Fortnight grids and the status bar. Merged on 2026-11-05.
- [x] The tidy pass: seven workers, no behavior change, every snapshot unchanged. Merged on
      2026-11-05.

## Follow-ups from the tidy pass

- [ ] One `visible_events()` and one `TimelineLayout` per frame. `sync_timeline_viewport` and
      `draw` both compute them. A frame cache in `App` removes the second computation.
- [ ] The search list filters and sorts on every frame while the search is open
      (`src/ui/modals/query_lists.rs`). A result list in the `Modal::Search` state that changes
      only with the query removes that work.
- [ ] `drag_preview()` runs two times per frame during a drag. One call per frame is enough.
- [ ] Move `SelectionContext` from `src/app/mod.rs` to `src/app/selection.rs`.
- [ ] The key hint constants `event_action_hint` and `FORM_HINT` in `src/ui/key_hints.rs`
      disagree with the literal hints of the Details and the form popups. Decide the text.
- [ ] The grab offset of a multi-day all-day drag in the time grids is 0 (`grab_offset_days`
      reads only `EmptyCalendarCell`). A drag by the last day of a three-day event lands wrong.

## Follow-ups from the today marks

The maintainer decided these items on 2026-11-06.

- [x] When the cursor is on today, the header of today looks the same as without the cursor.
      Decision: no change. The status bar shows no `sel` group on today.
- [x] The time of an event box. Decision: the start and the end time always follow the
      title, without a blank row.
- [x] The details of an event box. Decision: only the lines of the location and the notes,
      directly under the times. The Details popup shows all other fields.
- [x] The today shade `#2c1715` is a true color. Decision: keep it.

## Known bugs

The lint rework of 2026-10-17 found these defects. The lint fixes kept the behavior, so each
item is still open unless it says otherwise.

### Application state (`src/app.rs`)

- [x] `refresh_calendar_metadata` always says "Calendar created, but …". Rename, color change
      and delete show the same text.
- [x] `synchronize` ignores the errors of `calendar_capabilities()` and `calendar_sources()`.
      The user sees no message.
- [x] When `cache.load_snapshot()` fails during a delete, agendr drops the cache error. The user
      sees "event provider identity is unavailable" instead.
- [x] `format_recurrence` has no caller. Delete it.
- [x] `cached_interval` drops a `load_snapshot` error with `.ok()`. An update then refreshes
      only the new interval of the event. The old slot can stay stale until the next sync, and
      the user sees no message.

### Colors (`src/app.rs`, `src/config.rs`, `src/backend/mock.rs`)

- [x] Three separate hex color checks exist. All three accept a `+`, because
      `u8::from_str_radix` and `u32::from_str_radix` accept a leading sign. `#+f+f+f` parses
      as (15, 15, 15). Use one function that accepts only `#` and six ASCII hex digits.

### Rendering (`src/ui.rs`)

- [x] If `palette()` runs before `install_palette`, `get_or_init` stores the defaults. The
      palette from `[colors]` is then lost without a message. Today the order is correct by
      chance (`main.rs` installs it first).
- [x] `permission_message` has no caller. `app.rs` has its own copies of the texts. Delete it.

### Command line and terminal (`src/main.rs`, `src/cli/`)

- [x] `TerminalSession::enter`: if `Terminal::new` fails after the alternate screen and mouse
      capture are on, nothing restores the terminal.
- [x] Command output to a closed pipe panics with "failed printing to stdout: Broken pipe"
      (`agendr debug-events … | head`). Stop quietly with exit code 0 instead.
- [x] The cache recovery notice exists twice: once for stderr and once for the TUI.
- [x] The `eprintln!` of the cache recovery notice panics when stderr is a closed pipe.
- [x] The cache recovery notice says "has been quarantined" and "will be reloaded". Rewrite it
      in STE, and update `tests/cache_recovery.rs` with it.

### Diagnostics

- [x] `AGENDR_DEBUG`, `AGENDR_DEBUG_PIPELINE`, `AGENDR_DEBUG_IDENTITY` and `AGENDR_DEBUG_UI` write to
      stderr while the TUI owns the screen. The output damages the display. Move them to
      `tracing` with a capped log file, as schnattr does (`log_file.rs`).

### Fixed by the lint rework, without a regression test yet

These paths panicked before. They now return an error or use a fallback. Each one needs a
test.

- [x] `local_midnight` (`src/app.rs`): local midnight in a DST gap (America/Santiago,
      Asia/Beirut, America/Havana on the change day).
- [x] An all-day move of a provider event with `end <= start` (`src/app.rs`). It now shows
      "This event has no valid time interval".
- [x] `EventDraft::new` (`src/model.rs`): the next full hour in a DST gap.
- [x] `local_day_range` (`src/cli/debug_events.rs`): local midnight in a DST gap.
- [x] Mock seeding (`src/backend/mock.rs`): a fixture hour in a DST gap or overlap.
- [x] `calendar_color` (`src/ui.rs`): a non-ASCII color value such as `"#1ä234"`.
- [x] `calendar_color` (`src/ui.rs`): add a test for `Some("#+1+2+3")`. It gives the accent
      color since `parse_hex_color` rejects a sign.

### Rendering defects (found by the render snapshots, 2026-10-17)

Fix these after the refactor of `app.rs` and `ui.rs`, so that the refactor keeps every snapshot
unchanged. Each fix updates its snapshot (`just snapshots`).

- [x] Command palette: the query line never shows. `popup_block` has `Padding::uniform(1)` in a
      3-row area, so the inner height is 0.
- [x] Month view at 40x12: the content area is empty, with no "too small" message.
- [x] Week view at 40x12: the "Terminal is too small …" message is cut off. The header tabs
      show only "A" for Agenda, and "✓ Cached" is missing.
- [x] Calendar details: no space between label and value ("Backend createsupported").
- [x] Stale texts: the Calendar Manager says "Read-only information only — no calendar actions
      are available yet.", and Help says "gc Calendar Manager (read-only)".
- [x] Help: the key column is not aligned, and the `gd` row names one key for four views.
- [x] Event details at 80x24: the modal covers the header border, and the bottom hint is cut
      from the left.
- [x] Delete Calendar dialog: the bottom border shows an empty title gap.
- [x] Drag preview: it shows the internal event ID ("(mock-review)"), and the grid shows no
      ghost at the target slot.
- [x] Mock data: the weekly stand-up stores `days_of_week` as "Wed". The form expects the
      codes MO to SU, so the edit form selects no day.
- [x] At 80x24, the create, edit and help modals are taller than the content area.
- [x] The time zone is not injectable: `layout.rs` (`item_for_day`), `model.rs` (`occurs_on`,
      `display_start_date`, `EventDraft::new`) and `parse_date_jump` read `Local`. Pass the zone
      or the `Clock` in. The `_in(zone, ..)` variants exist now.
- [x] Use the zone variants: `Clock::Fixed` needs a zone type, then the App passes it to
      `item_for_day_in`, `occurs_on_in`, `display_start_date_in` and `EventDraft::new_in`
      (about 30 call sites in `src/app/`, `src/ui/`, `src/layout/timeline.rs` and
      `src/cli/debug_events.rs`). Then `tests/render_snapshots.rs` drops its manual
      `form.time_zone`. `EventDraft::new_in` still reads `Utc::now()`.
- [x] Quick Add reads `Clock::now()` in the machine zone. Use `Clock::zoned_now()` and the clock
      zone in `src/app/quick_add.rs` and `src/quick_add.rs`, then delete `Clock::now()`. Until
      then, the snapshot `quick_add_with_input` passes only on a machine in Europe/Berlin.
- [x] `src/app/recurrence_editor.rs` has its own `weekday_code`. Use `crate::model::weekday_code`.
- [x] On a day with a DST gap at 00:00, `item_for_day_in` returns `None` (`.earliest()?`).
      The day before the gap lost its events too, because its end was `None`.
- [x] The drag ghost covers only timed drags in the day and week views. Decide if all-day
      lanes and month cells also get a ghost.

### Found during the refactor (2026-11-03)

The refactor workers found these defects and left them unfixed, because a refactor does not
change behavior.

- [x] The Swift helper reports a denied calendar create as `permissionDenied`, but rename, color
      and delete use `permission_denied`. Rust maps the two codes to different errors.
- [x] An undo of an update without a provider identity does nothing and shows no message
      (`history_update` gives `None`).
- [x] A keyboard move or resize shifts an event in the repeated DST hour by one hour. The zero-day
      shift converts through local time with `earliest()` (`src/app/move_event.rs`).
- [x] Quick Add `weekly` makes a rule without weekdays. Ctrl-E then shows "Custom / Unsupported
      recurrence", and the form cannot edit the rule.
- [x] `MockBackend::events` also returns the fixture `mock-all-day-shifted` for the day before.
      Its comment says that the dates decide.
- [x] The Swift helper drops unknown `calendarIds` of `fetchEvents` without an error. Make sure
      what EventKit does with an empty calendar list.
- [x] The Swift helper gives a recurring occurrence the ID `occ-v1:…`, and `mutationEvent`
      compares with `eventIdentifier`. A caller that sends `id` instead of `providerId` fails.
- [x] The cache search does not match the calendar title, but `Event::searchable_text` holds it.
      Decision: both match it. The cache query joins the current calendar title.
- [x] The calendar details popup shows only the account as "Source". The metadata pane shows
      "account · provider".
- [x] `run_doctor` writes to stdout directly, so its tests cannot read the report. Give it a
      writer argument.

### Open decisions

- [x] The cache recovery notice does not name the quarantine path. `CacheRecovery` knows the
      paths (`quarantined_paths`). Decision: the notice names them.

## Tests

- [x] The PTY tests (`tests/pty_smoke.rs`) send keys after fixed delays. Under load, keys
      arrive before agendr is ready, or Esc and the next key arrive together as Alt-key. Wait
      for the screen instead (read the `script` transcript, or a ready marker). Then remove
      the PTY override in `.config/nextest.toml`.
- [x] Line coverage was 95.0%. Tests now cover the `open` call (`open_with`), the EventKit
      request errors and the cache recovery failures.
- [x] Line coverage was 96.0%. Tests now cover `clock.rs`, `worker/sync.rs`,
      `navigation.rs`, `event_form/handlers.rs` and `eventkit/connection.rs` (each 96% or more).
- [x] Line coverage was 96.8%. Tests now cover `main.rs` (96.9%), `recurrence_editor.rs`
      (100%) and `cli/output.rs` (100%).
- [x] Line coverage is 97.7% (2026-11-03, `just coverage`). No file is below 92%. The
      coverage work stops here. Each later change keeps the total at 97% or more.
- [x] `tests/pty_smoke.rs`: the drop test now reads the new start time from the cache. The
      resize test proves the redraw. `Terminal::draw` calls `autoresize` itself, so the event
      loop needs no `Event::Resize` arm.
- [x] `src/backend/eventkit/mod.rs` showed 88.5% in `just coverage`, because llvm-cov counts
      each instance of the generic `call<T>`. The non-generic `call_value` now holds the
      request path, and the file shows 98.4%.
- [x] `call_after_the_helper_exits_reports_a_reconnect_instead_of_waiting` failed sometimes
      after 5 s. The test now holds the spawn lock and waits until the writer is `None`.
- [x] A dropped `EventKitBackend` kept the supervisor task, the reader task and the helper
      process alive. Both tasks now hold a `Weak<ConnectionResources>`.
- [x] Other EventKit tests started a new helper script with a short limit. Each wait for a
      first start now uses `FIRST_EXEC_LIMIT` (30 s).
- [x] No test made sure that `open_with` passes `--` and then the URL to the program. A
      script in a `tempfile` directory now records its arguments.
- [x] `src/backend/mod.rs`: `OfflineBackend::new` sends `Disconnected` before a receiver exists.
      No subscriber of `subscribe_backend_state` gets the state.
- [x] `src/backend/eventkit.rs`: the decoder tries `CalendarError` first. The helper code
      `unsupported` becomes `Calendar(Unsupported)`, and the RSVP message ("RSVP in
      Calendar.app") is lost. `calendar_delete_failure_codes_round_trip` expects
      `Calendar(Unsupported)`, so the fix must keep both meanings apart.
- [x] `src/model.rs`, `Event::occurs_on`: the end of a timed event is inclusive. An event that
      ends at 00:00 also shows on the next day in the month view.
- [x] `src/cache.rs`, `replace_events`: it deletes only rows with `ends_at > start`. A
      zero-length event at the range start stays after the provider deletes it.

### Questions from the coverage tests

- [x] Quick Add: every word with `:` counts as a time, so "Call re: budget 10:00" fails with
      "Invalid time: re:". Decision: only a word that starts with a digit is a time.
- [x] Quick Add: `/alert:-5m` gives an alarm 5 minutes after the start. Decision: a negative
      count is invalid.
- [x] `config.theme = "light"` passes validation, but no code reads `theme`. Decision: agendr
      has no themes. It uses the colors of the terminal (see Follow-ups).
- [x] `ProtocolError::VersionMismatch` shows Rust debug text to the user ("received Some(1)").
- [x] A calendar-domain `permission_denied` does not set `BackendState::PermissionDenied`. Only
      the service code `permissionDenied` sets it. Decision: both set it.

## Follow-ups

- [x] `App` has six independent `bool` flags (`#[expect(clippy::struct_excessive_bools)]`).
      Model the related ones as enums.
- [x] Replace the hand-written argument parsing in `src/main.rs` and `src/cli/` with `clap`,
      as in schnattr.
- [x] `src/app.rs` has about 11,500 lines and `src/ui.rs` about 5,000. Split them into
      modules, as pure code motion (`src/app/`, `src/ui/`, 2026-10-17).
- [x] Restructure `App` and `ui`, behavior-preserving, with every render snapshot unchanged:
  - [x] One `StatusLine` type with `set_notice` and `set_error`. No legacy worker commands. One
        dispatch path in `main.rs`.
    - [x] The status expiry uses the wall clock of `Clock`, not a monotonic `Instant`. If the
          system clock moves back, a status stays visible longer.
    - [x] `WorkerCommand` has `#[expect(clippy::large_enum_variant)]`. Decide if the
          `EventMutation` gets a `Box`. It does: `WorkerCommand` is now 72 bytes, not about
          384. `AppCommand` (376 against 72 bytes) keeps the `expect`, because a handler
          result lives for one dispatch and a `Box` breaks 23 nested test patterns.
  - [x] Each form lives with its modal. All mode changes go through the modal stack. The six
        `bool` flags become enums where they belong together. One path for the calendar forms.
    - [x] Question: after a calendar change succeeds, agendr jumps to the Calendar Manager from
          any mode (`apply_calendar_success`). Keep this? Decision: only a change that a
          Calendar Manager form sent returns there (`calendar_change_form_is_open`).
  - [x] One shared frame and timeline layout for drawing, hit testing and the viewport. Pure
        geometry moves to `src/layout/`.
- [x] The Swift helper has no lint. Add `swift format lint --strict` to `just check`.
- [x] Use the terminal colors, not themes:
  - [x] Remove the `theme` key from `Config`, the validation, the tests and `README.md`.
  - [x] Change the default `Palette` (`src/ui/theme.rs`) from RGB values to the ANSI colors
        and `Color::Reset`, so that the terminal color scheme sets the look.
  - [x] Select the ANSI color for each `Palette` role together with the maintainer, in the
        live app. Then update the render snapshots (`just snapshots`). Decision: the accent
        stays blue, the borders keep the foreground, and the grid lines are dark gray. The
        snapshots record no colors, so none changed.
  - [x] Decide if the `[colors]` table stays as an override. It is removed. Only the
        calendars have colors.
- [x] Timeline: when the rows from `timeline.day_start` to midnight fit with rows to spare,
      the rows below midnight stay blank (three rows at 120x40). Decision: the grid starts
      earlier in that case.
- [x] Coverage, batch 3: `src/app/event_form/`, `src/app/worker/` and `src/app/alarm_editor/`.
      Use the normal tier or higher. Prove each new test with a mutation of the tested code.
- [x] `src/app/event_form/tests.rs` has 806 lines. Optional split into form tests, flow tests
      and shared helpers.
- [ ] Before the first release: create `webgefrickel/agendr` on Codeberg, clone
      `homebrew-tap` next to this repository, and run `just render` once more.
      Postponed: the first release comes in Q1 2027 at the earliest (decided 2026-11-03).
      Until then, the maintainer only pushes the source to Codeberg for the dotfiles
      install.
