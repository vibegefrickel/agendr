# AGENTS.md

This file is the entry point for each person and coding agent that works on agendr. Read it
first. Then read `docs/todo.md` for the open work.

## What this is

agendr is a keyboard-first calendar client for the macOS terminal, written in Rust. It is a fork
of [apple-tui-calendar](https://github.com/dmshvedchenko/apple-tui-calendar) (`tui-calendar`),
under the MIT license. Keep the license and the credit to upstream in `README.md`.

One process tree has two parts:

- The **Rust binary** `agendr` owns the views, the commands, the background worker and the SQLite
  cache.
- The **Swift helper** `agendr-service` owns the EventKit store. The binary starts it and talks to
  it over newline-delimited JSON on stdin and stdout (`docs/ipc.md`, protocol v4).

The binary never links EventKit. All calendar access goes through the helper.

The stack is ratatui 0.30, crossterm 0.29, tokio, serde, toml, rusqlite (bundled SQLite), jiff 1
and tuilibr. tuilibr is the shared terminal UI crate of schnattr, youtr, phewr and agendr. Cargo
builds it as the path dependency `../tuilibr`, so the tuilibr checkout must sit next to the
agendr checkout. There is no CI.

agendr has no release. The earliest date for a release is Q1 2027. Users clone the repository
and build agendr with `just install`.

## Build, test, run

```sh
just                 # = just check: fmt --check, clippy, swift-lint, audit, doctests, rustdoc, cargo deny.
                     # Every warning is an error (CARGO_BUILD_WARNINGS=deny)
just audit           # the shared block of the five Rust projects: taplo fmt, just --fmt, typos,
                     # cargo shear, and the nextest suite through cargo insta --unreferenced=reject.
                     # It runs the suite in check, so check has no separate test step.
                     # The tools come from the Brewfile of the dotfiles
just doc-test        # cargo test --doc --release: nextest does not run doctests
just fix             # clippy --fix + cargo fmt
just test [FILTER]   # cargo nextest (falls back to cargo test); builds the debug helper first.
                     # The filter matches test names: `just test --test pty_smoke` runs the PTY tests
just coverage        # line coverage per file (cargo-llvm-cov)
just coverage-html   # the same as an HTML report in target/llvm-cov/html
just build           # release binary + release helper, staged in target/release/
just run [ARGS]      # build, then start the TUI (`just run --mock` uses demo calendars)
just doctor          # build, then `agendr doctor`
just live-test       # the opt-in live test against a temporary calendar (needs Calendar access)
just install         # into PREFIX (default ~/.local): bin/agendr, libexec/agendr/agendr-service
just fmt | lint | doc | deny | outdated   # the single steps; `just --list` has the rest
```

The shared hooks of the dotfiles (`core.hooksPath = ~/.config/git/hooks`) run `just fmt-check
lint` before each commit and `just check` before each push. The worker merge runs `just check`
too. `git commit -n` skips the pre-commit hook once.

Plain cargo works too. Homebrew's rustup is keg-only, so run
`export PATH="/opt/homebrew/opt/rustup/bin:$PATH"` first. The justfile does this itself.

The repository pins the toolchain, the formatter and the lints:

- `rust-toolchain.toml`: stable, with rustfmt, clippy, rust-analyzer and llvm-tools. Edition
  2024.
- `rustfmt.toml`: 2024 style, stable options only.
- `Cargo.toml`, the `[lints]` tables: clippy `pedantic` plus some restriction lints. In
  `just check`, every warning is an error.
- `clippy.toml`: the thresholds.
- `deny.toml`: licenses (MIT-compatible only), advisories, duplicate versions, sources.
- `rust-analyzer.toml`: clippy as the checker of the editor, its own target directory, the
  import style.
- `.config/nextest.toml`: the test timeouts.
- `.swift-format`: the Swift helper style. 4 spaces, 100 columns, every rule on (`just swift-lint`).
- `.editorconfig`.

Files at run time:

- Config: `~/.config/agendr/config.toml` (`$XDG_CONFIG_HOME/agendr`). `agendr config path`
  shows the active file.
- Cache: `~/.cache/agendr/cache.sqlite3` (`$XDG_CACHE_HOME/agendr`, SQLite WAL, schema v4).
  With `--mock`, agendr uses `mock-cache.sqlite3` in the same folder, so
  that a demo run never changes the real cache.
- Log: `agendr.log` in `~/.local/state/agendr` (`$XDG_STATE_HOME/agendr`). At 10 MiB
  (`tuilibr::log_file::DEFAULT_CAP`), it moves to `agendr.log.1`. The files are owner-only
  (0600). `AGENDR_LOG` sets the `EnvFilter`, and the default is `warn`.
- Overrides for tests and other install paths: `AGENDR_CONFIG` (the config file),
  `AGENDR_DATA_DIR` (one folder for the cache and the log), `AGENDR_SERVICE`, `AGENDR_LOG`.

### Install layout

`just install` writes a prefix: `bin/agendr` and `libexec/agendr/agendr-service`. The binary finds
the helper at `../libexec/agendr/agendr-service` relative to itself.

## Rules

### Architecture

- **The helper is the only EventKit client.** Rust code talks to calendars only through the
  `CalendarBackend` trait (`src/backend/mod.rs`). `EventKitBackend` speaks the IPC protocol,
  `MockBackend` holds demo data for `--mock` and the tests.
- **A protocol change increases `IPC_PROTOCOL_VERSION`** in Rust and in Swift together. A
  helper with another version fails with a clear error. Update `docs/ipc.md` in the same change.
- **Each overlay owns its state.** A `Modal` variant (`src/app/modal/`) holds the form, the
  input or the flow of its overlay. Only `enter_modal`, `replace_modal`, `leave_modal`,
  `close_all_modals` and `reset_modals_to` change the stack. `App::mode()` reads the top of it.
  `Modal::CalendarManager` holds the pane with the key focus (`CalendarManagerFocus`): the list
  or the details form.
- **The confirm modals have no box.** `DiscardConfirm`, `Delete`, `RecurringScope` and
  `CalendarDeleteConfirm` ask one question. `App::question()` gives their `Question`. The
  omnibox row under the bar shows it (`OmniboxView::Question`). A handler reads its key through
  `App::question_choice`.
- **One path from the UI to the worker.** A handler returns an `AppCommand`. `App::dispatch`
  gives an event mutation its session and its undo record and returns the `WorkerCommand`.
  `main.rs` sends only what `dispatch` returns. Two changed calendar rows are one command:
  `Ctrl-S` in the details pane sends `WorkerCommand::Sequence` with one
  `CalendarTextForm::to_command` result per changed row.
- **The status line has one writer.** Use `set_notice`, `set_error` and `clear_status`
  (`src/app/status.rs`). The omnibox reads `visible_message()` for its status text, and the
  status bar reads `backend_status()` for its icon. Neither has a rule of its own.
- **One layout for drawing and the mouse.** `FrameLayout` and `TimelineLayout`
  (`src/layout/`) compute every rect once. `FrameLayout` gives the body, the bar row and the
  omnibox row. `sync_timeline_viewport` returns the `FrameView`
  of the frame (`src/app/frame.rs`). It holds the visible events, the time grids with the
  painted runs of each day, and the Month day grid with its cell buckets. It also holds the
  Year and the Years layouts, the drag preview and the Calendar Manager panes
  (`CalendarManagerLayout`).
  `draw_view` and `calendar_hit_geometry_of` read it. `draw` and `calendar_hit_geometry` are
  wrappers for the tests. Never compute a rect again in a draw function.
- **The app clock owns the time and the zone.** App, UI and layout code read
  `app.clock.zoned_now()`, `today()` and `zone()` (`src/app/clock.rs`). `zone()` gives a
  `jiff::tz::TimeZone`. They pass `&zone` to the `_in` functions. They never read
  `TimeZone::system()`, `Timestamp::now()` or `ZonedDateTime::now()`. A local date and time
  becomes an instant only through `model::local_time::resolve`, so that a DST gap has no instant
  and each caller picks `single`, `earliest` or `latest`. The start of a local day comes from
  `local_time::start_of_day`: the end of a gap, or the earlier midnight of an overlap. The last
  date of an interval comes from `local_time::end_date`.
- **The time words come from tuilibr.** The date jump parses through `tuilibr::time::Spoken`,
  and the insert line reads its clock words through `tuilibr::time::{ClockWord, Meridiem}`.
  agendr keeps only its own rules on top: the ranges, the 24:00 range end, the separate am/pm
  word and the 1970 to 2069 filter. If agendr needs another rule for a word that tuilibr reads,
  ask tuilibr for the change. Do not copy the rule into agendr.
- **Instants keep the text of the old writer.** The cache and the IPC write instants only through
  `model::instant` (`rfc3339`, `wire`, `serde_wire`), never through the `Display` or the serde
  form of `jiff::Timestamp`. The forms differ in the fraction, and SQL compares the cache text.
- **Rendering never waits.** The UI thread draws from `App` state only. The worker
  (`spawn_worker` in `src/app/worker/mod.rs`) talks to the backend and the cache and sends `WorkerUpdate`
  values back. The UI sends `WorkerCommand` values to the worker. The worker keeps only the
  last waiting range load (`skip_stale_ranges`). A skipped retry of the same interval makes that
  load a `RefreshRange`. A helper recovery sends `Refresh` and then `EnsureRange` for the visible
  range. `App::pending_calendar_toggles` keeps a calendar toggle across a stale snapshot.
- **One key map for the text fields.** Every text input holds a `TextField`
  (`tuilibr::text_field::TextField`).
  A mode handler takes its own keys first. Then it calls `App::handle_text_key`, which calls
  `tuilibr::text_field::edit_for_key` and `TextField::apply`. `focused_text_field`
  (`src/app/text_input/`) is the one list of the inputs. The draw scrolls the field:
  `TextField::visible` keeps the cursor in its window and stores the window. The four typed lines
  draw through `tuilibr::frame::draw_omnibox`. A right text of the omnibox gives way when it
  leaves the typed text fewer than 12 columns. The other fields draw through
  `frame::draw_text_field` with `Rows::One`, and the Notes field of the editor with
  `Rows::Wrapped` in three rows. The returned position sets the terminal cursor.
- **One keymap rule for the tuilibr apps** (decision 14 in `docs/plan.md` of tuilibr). A single
  key is a frequent action with one verb in every app: `a` adds, `x` removes, `e` edits, `J` and
  `K` move, `r` loads again, `i` enters a focused box, and `e` never does. The prefix `g` goes.
  Its keys and the which-key hint of the bar read one table, `GO_KEYS`. A command (`:name`) is
  for a rare, destructive or parameterized action. `COMMANDS` feeds the parser, the Tab
  completion and the last section of the Help. agendr has no `B`. agendr has no `gg`, because
  its date grid has no top.
- **`Ctrl-G` goes through the event loop.** The key handler only stores an `EditorRequest`.
  `event_loop::run` reads `take_editor_request()` after each turn. It drops the `EventStream`
  and takes the wake-up that the drop leaves in the input reader of crossterm
  (`take_stale_stream_wake`), else a key right after the editor waits until the next key.
  Inside `tokio::task::block_in_place`, it calls `Session::lend_keeping(terminal, None, ..)`
  with `tuilibr::text_field::editor::edit_text` (the editor opens in insert mode with the
  cursor at the end). `lend_keeping` gives the terminal to the editor, takes it back and
  repaints every cell on the next draw. Then it makes a new `EventStream` and calls
  `App::apply_editor_result`. The worker runs on, and its updates wait in the channel. When
  the take-back fails after the editor ran, `keep_lent_value` decides through
  `Session::is_active`. If the session is not active, agendr calls `resume` one more time. If
  the session is then active, agendr applies the text, shows the first error in the status line
  and runs on. If the session stays inactive, agendr ends with a lost-terminal error, and the
  edited text is lost. agendr never runs in cooked mode. A failed release ends agendr.
- **SIGINT and SIGQUIT end agendr like `q`.** `QuitSignals` in `src/event_loop.rs` holds the
  tokio signal streams for the whole session. The helper runs in its own process group, so
  terminal signals do not reach it. On quit, `run_tui` restores the terminal first. Then it
  drops the command sender and waits up to 5 s for the worker. The worker runs each waiting
  command, then calls `CalendarBackend::shutdown`. The helper ends on EOF, and `kill_on_drop`
  stays the fallback.
- **The folders come from `agendr::folders`.** `Folders::from_env` gives the config, the cache
  and the log folder through `tuilibr::dirs::AppDirs`. No other code builds these paths.
- **The cache is disposable.** A corrupt cache moves aside, and agendr starts with a new one
  (`Cache::open_with_recovery` in `src/cache/recovery.rs`). agendr refuses a cache from a newer
  schema and does not delete it. A range that fails to refresh loses its coverage
  (`Cache::forget_coverage`), so that the next view fetches it again. A store change or
  `Refresh` forgets the coverage outside the window and deletes its events
  (`Cache::prune_outside_keeping`). It keeps and fetches again only the last visible range.
- **A second agendr process sees the writes of the first.** The `metadata` key `revision`
  increases in the transaction of each write that changes calendar or event rows.
  `load_snapshot` stores the revision of its snapshot in the `Cache` value and its clones.
  `refresh_changed` and `ensure_range` send a snapshot when a row changed or the revision
  differs. Only a covered range without a newer write sends no snapshot: then
  `RangeLoader::ensure_range` gives `None`, and the worker sends only `RangeLoaded`.
- **Every cache transaction is IMMEDIATE** (`Cache::with_connection`). A second agendr process
  then waits for the write lock and does not fail with "database is locked".
- **A cache schema change increases `CACHE_SCHEMA_VERSION`** (`src/cache/schema.rs`) and adds a
  migration step. Never change the SQL of an old step. The one transaction around all steps
  belongs to `Cache::migrate`.
- **The backend state clears after a denial.** After `PermissionDenied`, the first successful
  `listCalendars` or `fetchEvents` reply sends `Connected`.
- **Writes keep what agendr does not understand.** Custom, absolute or provider-specific alarms
  and attendee data stay untouched on save. A field without an editor is read-only.
  An unchanged text field goes out byte-equal, and an unchanged start or end keeps its instant.
  An undo keeps the alarms when the change kept them. A delete of an event with an organizer or
  attendees has no undo, because a restore can only make a private copy. An unchanged repeat end
  date keeps its instant. An unchanged zero-length timed event goes out with `Preserve`. A URL
  text that the helper cannot read fails the save and keeps the stored URL.

### Code style

- **Functions stay small.** The clippy limit is 150 lines. Functions take fewer than 7
  arguments. A larger set of arguments is a struct.
- **Pure code motion stays pure.** A refactor does not change behavior. Features and fixes come
  separately.
- **Idiomatic, short Rust.** Use `let else`, `is_some_and`, iterators and small functions. Give
  each new function a one-line doc comment that says why, not what.
- **Lints are configuration, not attributes.** The lint set is in `Cargo.toml`, the union of the
  tuilibr lints. A local exception is `#[expect(lint, reason = "...")]`, never a bare `#[allow]`.
  If the exception is no longer necessary, `expect` fails the build. `missing_docs` and
  `missing_debug_implementations` are on: each public item has a one-line doc, and each public
  type has `Debug`. `[lints.cargo] unused_dependencies` replaces `unused_crate_dependencies`.
  The table equals the table of tuilibr, with the cast lints on. A function that can be `const`
  is a `const fn`. The first paragraph of a doc comment is one short summary line.
- **A module with submodules is a folder with `mod.rs`.** `self_named_module_files` refuses a
  `name.rs` next to a `name/` folder.
- **No `unwrap` or `expect` outside tests.** clippy enforces this. A panic in the TUI leaves the
  terminal in raw mode. `install_panic_hook_with` in `main.rs` restores the terminal on a panic
  and logs a panic of a worker thread.
- **No `println!` or `eprintln!` while the TUI runs.** Output to stdout or stderr damages the
  screen. Command-line output goes through `CommandOutput` (`src/cli/output.rs`). A closed
  stdout then ends a command with exit code 0.
- **Diagnostics use the `tracing` macros.** Event titles go only to `trace`. Per-frame lines
  go only to `trace`, because a log write on the UI thread makes rendering wait.
- **Channel sends use `SendOrDrop::send_or_drop`** (`src/channel.rs`). That module is the one
  place that says why a failed send needs no handling. Do not write `let _ = tx.send(..)`.
- **A renderer builds one `CalendarColors` per draw** and reads it per event.
  `calendar_color_of` is for single lookups in tests.
- **A highlight of the active state goes through the tuilibr styles, never through an own
  colour literal.** Use `frame::selection()`, `frame::unfocused_selection()`, `frame::pill()`,
  `frame::selected_pill()`, `frame::accent()` or `frame::accent_bold()` (`src/ui/theme.rs`:
  `selection_style`, `accent_style`). Content colours stay agendr's: today, the weekend, the
  mode blocks and the calendar colours on the event boxes. The muted and the error colours of
  the palette are `frame::dim_color()` and `frame::alert_color()`. Headings use
  `frame::heading()`, like the help headings of tuilibr.
- **Slice text by character, never by byte.** Event titles and notes contain umlauts and
  emoji. Byte slicing of `&str` panics on them (`clippy::string_slice`).
- **Convert integers with `try_from` or `tuilibr::cells`, not `as`.** clippy enforces this. A
  cell count goes through `tuilibr::cells::to_u16` or `to_usize`. Another value goes through
  `try_from` with a stated fallback. A cast that is right by the math keeps
  `#[expect(clippy::cast_..., reason = "...")]`.
- **The lints deny `unsafe`.** A single exception needs `#[expect(unsafe_code, reason = "...")]`
  and a `// SAFETY:` comment.
- **One formatter, one style.** Use rustfmt with `rustfmt.toml`. The hook runs
  `cargo fmt --check`.
- **No abbreviations** in names: `calendar`, not `cal`. `event`, not `ev`.
- **Language:** code, comments and docs are in English. Write docs and comments in ASD-STE100
  Simplified Technical English: short sentences, active voice, simple tenses, no "should".
- **Edit Rust mechanically with care.** Replace whole functions, or anchor on unique lines.
  Regular expressions over code that rustfmt wrapped fail often.

### Tests

- **Each change comes with a test** that fails without the change. A bug fix gets a regression
  test first.
- **Unit tests live next to the code** in a `#[cfg(test)] mod tests`. Process-level tests live
  in `tests/`:
  - A drag test starts through the real press: `press_on_event` in `src/ui/test_support.rs`, and
    its copy `tests/common/drag.rs` for the integration tests (included through `#[path]`).
  - `pty_smoke.rs` drives the real binary in a pseudo-terminal through `script`. The session
    helper is `tests/common/pty.rs`.
  - `cache_recovery.rs` starts the binary with a corrupt cache.
  - `cli_folders.rs` starts the binary with `HOME` in a temp folder and checks the XDG paths.
  - `cli_arguments.rs` and `cli_broken_pipe.rs` check the arguments, the exit codes and a
    closed stdout.
  - `debug_events_without_helper.rs` starts `agendr debug-events` from a binary copy without
    a helper and checks the unavailable report.
  - `render_snapshots.rs` renders every zoom level and modal at several sizes into insta snapshots
    (`tests/snapshots/`). The fixture uses `App::with_clock(.., Clock::Fixed(..))` with a
    Europe/Berlin instant and `MockBackend::seeded_at_in(&berlin(), date)` with a
    `jiff::tz::TimeZone`. After an intended visual change, run `just snapshots` and
    read the `.snap` diff. A refactor must keep every snapshot unchanged. The snapshots of the
    questions are `*_question_120x40`. They replace the old `*_confirm` and `*_scope` names.
    The fixture `dense_day_app` (`src/ui/test_support.rs`) uses a fixed day (2026-11-18) and a
    fixed clock at noon of that day in the zone of the machine, so no test reads the real clock.
    The fixture `app_with_mock_events` (`src/app/test_support.rs`) seeds the mock events around
    `MOCK_DAY`, the same day, with the same fixed clock.
  - `eventkit_ipc.rs` talks to the debug helper (`AGENDR_SERVICE`). If no helper build exists,
    it skips. `just test` builds it first. It also runs `agendr-service --self-test` (debug
    build only), which checks the update rules and the request errors without
    calendar access.
  - `performance_audit.rs` is `#[ignore]`. Run it with
    `cargo test --release --test performance_audit -- --ignored --nocapture`.
  - `eventkit_live.rs` is `#[ignore]` and opt-in. Only `just live-test` runs it, because the
    recipe sets `AGENDR_LIVE_CALENDAR_TEST=1`. Without the variable, full Calendar access or a
    helper build, each test skips. Each test makes a temporary calendar
    `agendr-live-test-<unique>`, works only in it, and a drop guard deletes it again.
- **Tests never touch the real calendars or the real cache.** Use `--mock` or `MockBackend`,
  `tempfile` directories, `AGENDR_CONFIG` and `AGENDR_DATA_DIR`. The one exception is
  `tests/eventkit_live.rs`: it runs by hand only and works in its own temporary calendar.
- **Tests read a drawn buffer through `tuilibr::frame::buffer`** (`rows`, `row`, `find`,
  `joined`). The text of the whole screen is `buffer::joined(..)`.
- **Read the coverage before and after a change** (`just coverage`). New code needs tests. A
  file with low coverage gets tests before a refactor.

## Layout

```
src/main.rs            process entry: argument dispatch, the startup notices, the backend connection
src/event_loop.rs      the redraw cycle: input, worker updates and the tick
src/cli/mod.rs         command-line commands (cache, config path), parse errors, logging setup
src/cli/args.rs        the clap arguments; the doc comments are the help text
src/cli/doctor.rs      `agendr doctor`
src/cli/debug_events/  `agendr debug-events`: local_layers.rs (cache, app, renderer), provider_layers.rs (EventKit)
src/cli/output.rs      CommandOutput: stdout writes that end quietly on a closed pipe
src/folders/           the XDG folders of the config, the cache and the log
src/lib.rs             the library: module list
src/app/mod.rs         App state, constructors, apply_update; re-exports
src/app/snapshot.rs    apply_snapshot: the selection and the calendars across a snapshot
src/app/frame.rs       FrameView: the visible events of the Agenda, the time grids and the Month, the
                       time grid layouts with their painted runs, the Month grid with its cell
                       buckets, the Year and the Years layouts, and the drag preview of one frame
src/app/selection.rs   the visible events, the selected event and its moves
src/app/navigation.rs  the visible range and its request, the date and view moves
src/app/action.rs      UserAction and execute_action: the one path from a key, the command line or a drop
src/app/clock.rs       Clock: the time source, a fixed `ZonedDateTime` or the system clock
src/app/worker/       the background worker: mod.rs (commands, updates, the loop), event_change.rs,
                       calendar.rs, sync.rs (cache window and visible ranges), open_url.rs
src/app/history/        undo and redo, the mutation session: record.rs (the undo record of a new
                       change), replay.rs (the undo and redo steps)
src/app/status.rs      StatusLine: the only writer of the status line, its expiry and priority
src/app/dispatch.rs    AppCommand and App::dispatch: the one path from the UI to the worker
src/app/keys/           key dispatch per mode and the normal mode; overlays.rs (Help, search,
                       date jump); `GO_KEYS`, the one table of the `g` keys and their bar hint
src/app/modal/         Mode, Modal (each overlay with its state), the modal stack, the interaction context
src/app/question.rs    Question: the text and the answers of the confirm modals; the omnibox and the handlers read it
src/app/drag/           the drag types: pointer.rs (press, move, release), session.rs (start, preview,
                       drop, checks), target.rs (the move target of a drop), wheel.rs
src/app/move_event/    the keyboard move and resize, and the update that moves an event
src/app/zoom.rs        Zoom: the levels, the steps and the fit rule per terminal size
src/app/timeline.rs    the timeline viewport (scroll, the day start)
src/app/command.rs     the command line (`:`): the `COMMANDS` table of `tuilibr::frame::CommandSpec`, Tab
                       completion and the run of a command
src/app/search/        search query, ranking, date jump
src/app/insert_line/   the insert line in the App (the parser is src/insert_line/)
src/app/text_input/    the mode-key precedence of the text fields, the Ctrl-G editor request and the focused field list
src/app/calendar_forms/  the Calendar Manager: details.rs (the details pane form, its keys and
                       its save), handlers.rs (the list keys, the create form and the delete question), changes.rs (the
                       worker results of calendar changes)
src/app/event_form/    the event editor: mod.rs (state, constructors), fields.rs, editing.rs,
                       draft.rs (draft and time mutation), handlers.rs (keys, save, open),
                       confirmations.rs (delete and recurring-scope questions)
src/app/alarm_editor/   the alarm editor: keys.rs, text.rs (the alarm text syntax)
src/app/recurrence_editor/  the recurrence editor: syntax.rs (the repeat text parser and the sentence)
src/app/test_support.rs, src/ui/test_support.rs, src/test_time.rs  the helpers that the unit tests of several modules share;
                       src/test_time.rs gives the test zones and instants: berlin(), santiago(), utc(..), zoned(..)
                       and the test-only trait EventsInRange (events(start, end, ids) over fetch_events)
src/app/tests/         App tests by topic. The editors and the worker keep their tests in
                       `<module>/tests/` directories, one file per topic
src/ui/mod.rs          draw, sync_timeline_viewport; re-exports calendar_hit_geometry
src/ui/theme.rs        the palette (ANSI roles, the weekend and today shades), the selected colors, the shared styles;
                       selection_style and accent_style come from tuilibr::frame
src/ui/calendar_colors.rs  the map from the calendar colors to the twelve theme colors (red and green last), and CalendarColors, the map of one draw
src/ui/timeline/       the time grids of the day levels and the Fortnight: mod.rs (grid, headers), events.rs (event boxes), tests/ (by topic)
src/ui/month/          the day grid of the Month level
src/ui/agenda/         the Agenda level: the events of the selected day
src/ui/year.rs         the Year level: twelve month blocks as a day selector
src/ui/years.rs        the Years level: the years from 1970 to 2069 as a year selector
src/ui/drag_preview/   the drag preview box above the grids
src/ui/chrome/         status_bar/ fills the BarView of the tuilibr status bar; omnibox/ picks the OmniboxView of the last row
src/ui/calendar_manager/  the Calendar Manager: mod.rs (the two tuilibr pane boxes: the list and the details),
                       forms.rs (the create popup)
src/ui/modals/         one file per popup: query_lists (the result list of the search, at the bottom of the
                       body), form (form/view.rs: the read-only VIEW), help.
                       Every popup draws its frame through tuilibr::frame::dialog_box, and the Help renders section_lines
src/ui/text/            shared text helpers: width.rs (label fit, wrap), hyphen.rs (word breaks),
                       widgets.rs (the label and value styles, form rows, empty state, the dialog share of the body), time.rs (clock text)
src/layout/mod.rs      pure day geometry (no ratatui); re-exports
src/layout/frame.rs    FrameLayout: body (the view, the Calendar Manager and the popup bounds), the bar and the omnibox
src/layout/calendar_manager.rs  CalendarManagerLayout: the two pane boxes, their inner areas (tuilibr pane_inner plus
                       padding) and the list rows of one frame
src/layout/timeline/   TimelineLayout: mod.rs (days, all-day lanes, viewport), segments.rs, runs.rs
                       (the painted box runs of the timed events)
src/layout/month.rs    the day grid of the Month level; MonthGrid holds it with the cell buckets of one frame
src/layout/agenda.rs   the agenda rows of the selected day
src/layout/year.rs     YearLayout: the month blocks and one mouse cell per day
src/layout/years.rs    YearsLayout: one decade per row and one mouse cell per year
src/layout/hit_geometry/    calendar_hit_geometry: the mouse targets from the same layouts
src/hit_test/          pure hit testing of the calendar grid and the Calendar Manager for the mouse
src/input.rs           provider-neutral input types
src/terminal_input.rs  crossterm events -> input types
src/insert_line/        the insert line parser (`a`): lexer.rs, time.rs, calendar.rs, days.rs (the days
                       phrase), repeat.rs (the repeat and the count), result.rs
src/range/             loads EventKit ranges into the cache; diagnostics.rs holds the debug logs
src/cache/             the SQLite cache: mod.rs (Cache, stats), schema.rs (version, migrations),
                       recovery.rs (quarantine), coverage.rs (fetched ranges), queries.rs
src/channel.rs         SendOrDrop: channel sends whose failure needs no handling
src/config/            config.toml, defaults, validation; tests in config/tests.rs
src/model/             mod.rs (fetch types, Snapshot), calendar.rs, event.rs, draft.rs, mutation.rs,
                       recurrence.rs, alarm.rs, instant/ (the cache, wire and compact text of an instant),
                       local_time.rs (local time to instant, the zone name)
src/backend/mod.rs     CalendarBackend trait and BackendState; error.rs (BackendError), offline.rs (OfflineBackend)
src/backend/eventkit/  the IPC client: mod.rs, request.rs (the request path), connection.rs (helper process), protocol.rs (wire
                       format), service_path.rs (helper path search)
src/backend/mock/      demo calendars for --mock and the tests: seed.rs, calendar_backend.rs

macos-calendar-service/  the Swift helper (SwiftPM, one executable, embedded Info.plist)
  Sources/CalendarService/  main.swift (dispatch, stdin loop), EventCodec, RecurrenceCodec,
                       CalendarCodec, AllDayDates, EventFields, EventRequests, CalendarManagement,
                       CalendarAccess, Failures, SelfTest, UpdateRules (fields that an update writes)
docs/ipc.md            the IPC protocol
docs/keybindings.md    all key bindings
docs/todo.md           the open work
```

## Gotchas

- **jiff 1.0 calls the zoned type `ZonedDateTime`** and the method `to_zoned_datetime`.
  `civil::DateTime::to_zoned_datetime` and `AmbiguousZonedDateTime::earlier` give an instant in a
  DST gap: use `model::local_time::resolve`.
- **A `Span` with days on a `Timestamp` panics.** Exact durations on instants use
  `SignedDuration`. Calendar days and months on `civil::Date` use `Span`. `N.days()` panics beyond
  7,304,484 days: use `Span::try_days` for an unbounded value.
- **jiff gives `hour()`, `minute()`, `day()` and `month()` as `i8`.** `hour() * 60` overflows. Use
  `layout::minute_of_day`.
- **jiff reads the macOS tz database** (`/usr/share/zoneinfo`). `TimeZone::get` ignores the case of
  the name. A POSIX rule in `TZ` gives a system zone without an IANA name, so
  `local_time::zone_name` then reads the `/etc/localtime` link.
- **ratatui 0.30 `Terminal::clear` asks the terminal for the cursor position.** A
  pseudo-terminal without a reader never answers, and agendr stops with "The cursor position could
  not be read". `tuilibr::terminal::Session` clears the screen through crossterm in `enter` and
  `resume`. The session hides the cursor on enter, and its mouse modes are 1000, 1002 and 1006.
- **The PTY tests wait for the screen.** `tests/pty_smoke.rs` starts agendr through
  `script -q -F` at 120x40 and replays the transcript on a virtual screen. Each step writes keys
  and waits until a text appears or goes away (`Session::press`, `Session::press_until_gone`).
  - Without `-F`, macOS `script` writes the transcript only every 30 seconds.
  - Without `stty cols rows`, the terminal is 0x0, and agendr draws no text.
  - End each write that contains Esc with the Esc. Wait for its result before the next write.
    If the next key follows at once, crossterm reads Esc and that key as Alt-key.
  - Do not use a notice or the right edge of the bar as a signal. A notice stays for only 8 s.
    A backend state changes only the icon at the right edge of the bar. The mode block
    (` INSERT `) and the typed text of the omnibox (`+Lunch`) are stable signals.
  - After a save, the worker sends the success update before it saves the cache. Wait for the
    changed list or grid, or poll the cache (`Session::wait_for_cache`). The event loop applies
    a waiting worker update before a key (`biased;`), so a key after the cache wait sees the
    success of the save.
  - agendr draws each frame between the DEC 2026 synchronized-update marks
    (`tuilibr::terminal::draw_synchronized`). The panic hook of tuilibr ends an open update.
    `Session::screen`
    shows only complete frames, so a wait never returns on a half-drawn screen.
  - Do not run a second cargo command in the same target directory while the PTY tests run.
    Each cargo run re-links `target/release/agendr`, also when nothing changed, and a test that
    starts agendr in that moment gets a blank screen. Run a parallel load from another
    `CARGO_TARGET_DIR`.
- **rusqlite 0.38 and newer read no `u64`.** Read `COUNT(*)` as `i64` and convert it.
- **Tests must not depend on the Calendar permission.** The permission state differs from
  machine to machine. Only `agendr doctor` and the live app read it.
- **The first exec of a new file is slow on macOS.** macOS examines a new executable file at
  its first start. This can take about 6 s. A test that writes a new helper script must not
  use a short limit for the first start of that script.
- **Without `--mock`, the helper search can reach the real calendars.** The search does not
  stop at `AGENDR_SERVICE`. It also looks next to the real path of the binary. When the start
  folder is the checkout that built agendr, it also looks in
  `macos-calendar-service/.build/{release,debug}` of that checkout. A test that needs
  "no helper" copies the binary into an empty `tempfile` directory, starts it there and
  removes `AGENDR_SERVICE` (`tui_shows_the_offline_cache_when_the_helper_is_missing_in_a_pseudo_terminal`).
- **A test that starts the binary without `AGENDR_DATA_DIR` and `AGENDR_CONFIG` sets `HOME` to a
  temp folder and removes the `XDG_*_HOME` variables.** Else agendr reads and writes the real
  folders.
- **`--disable-sandbox` for SwiftPM.** SwiftPM fails inside sandboxed shells and agents without
  it. The justfile passes it by default (`SWIFT_BUILD_FLAGS` overrides it).

## Workflow for agents

1. Read `docs/todo.md` for the current list.
2. Run `just check` after each change. If clippy has suggestions, run `just fix` first.
3. Follow the git rules in the global `CLAUDE.md` (`~/.claude/CLAUDE.md`, section "File
   handling and git"). No other git rule exists. The orchestrator commits its own work. A commit
   is final. Only the maintainer pushes. A rextrees worker changes no git state.
