# Changelog

All notable user-facing changes are documented here. This project follows
[Semantic Versioning](https://semver.org/).

## Unreleased

### Changed

- Today stands out in red in every level. The time grids and the Month give
  today a dark red shade, and the time grid header shows `▶ WED 14 ◀`. The
  line of the current time crosses the today column above the events, with
  `NOW` in the middle, and a thin line marks the same row in the other days.
  The Agenda header of today starts with a `TODAY` block, and the Month grid
  uses box-drawing junctions.
- One timeline with a zoom replaces the Day, Week, Month and Agenda views. `+`
  and `-` step from the one-day Agenda over 2 to 13 day columns, the Fortnight
  and the Month to the Year. A level is reachable only when the terminal can
  show it. `j` and `k` move among the events of the selected day in the day
  levels. `i` opens the insert line for the selected day. The keys `gd`, `gw`,
  `gm` and `ga` and the config key `default_view` are removed.
- The Fortnight and the Month cells are mini agendas: the day number, the
  all-day events, then `HH:MM Title` rows. A continued multi-day event shows
  `› Title`. The Fortnight shows the location of a timed event.
- The Year level shows twelve months as a day selector. Today and the selected
  day are marked. A click selects a day, and `Enter` shows seven days from it.
- The Agenda level is a centered list of the selected day: all-day events
  first, then the timed events with their time ranges, `↑` and `↓` for a
  multi-day event, and the location. The calendar name column is gone, the
  bullet color shows the calendar. An empty day shows "No events".
- The insert line (`i`) parses `[HH:MM[-HH:MM]] title [@ location] [/ notes]
  [IN calendar]` for the selected day and shows a preview. `Enter` saves the
  event, and `Ctrl-E` opens the full editor with the parsed values.
- The day levels step by two: Agenda, 3, 5, 7, 9 and 11 days, then the Fortnight.
  One step is a visible change, and the day columns stay below twelve.
- The Month render at 10000 events takes about 3 ms instead of 26 ms, the
  structured search 2 ms instead of 14 ms, and the renderers build the calendar
  color map once per draw. The modules are split by topic. No behavior change.
- The bottom bar works like the status line and the command line of vim, without
  a border. The status bar shows the mode in a colored block, the selected day
  when it is not today, the next event within seven days (`NEXT:`), and at the
  right the zoom level, the date with the time and the sync state. The message line
  under it shows the typed query of the palette, the search and the date jump,
  or a notice or an error. The footer key hints are gone, and the Help lists
  every key.
- The Fortnight shows two stacked seven-day time grids with a shared viewport
  and a stable start, instead of mini agenda cells. The grids move only when
  the selected day leaves them. The Month keeps the mini agenda cells.
- The Year level spreads over a large terminal: the day cells grow to five
  columns, a blank row separates the weeks, and the months get equal gaps.
- Event colors follow the terminal theme. Each calendar maps to the theme
  color with the nearest hue and brightness, among the twelve chromatic ANSI
  colors. Two calendars with one hue get two different colors as long as a
  color is free. A gray calendar gets a gray. The event text is the terminal
  background color on the theme color.
- Saturdays and Sundays get a dark gray background in the day columns, the
  Fortnight and Month cells and the Year. The Agenda header is centered with a
  rule of its own length under it, and the places or the first line of the
  notes start in one column after the widest title.
- Quick Add is removed. `a` opens the insert line, like `i`. The date words, the
  `#calendar`, `/repeat:` and `/alert:` tokens are gone. The full editor keeps
  the recurrence and the alarms.
- The Day and the Week view paint every timed event as a filled box in its
  calendar color, with an edge on each side. The edges turn bright when the
  event is selected. A long event is a box too, with its title and its times,
  instead of a rail and a single label row. A title wraps over the rows of its
  box and ends with an ellipsis when the rows are not enough. A `↑` or a `↓`
  marks an event that continues above or below the visible hours.
- `agendr debug-events` reports one rendered rectangle per event, with the full
  height of the event, instead of one per 15-minute segment.
- The project is renamed from `tui-calendar` to `agendr`. The binary is `agendr`,
  the helper is `agendr-service` in `libexec/agendr/`, the configuration and data
  directories are `agendr`, and the environment variables use the `AGENDR_`
  prefix. Move an existing `tui-calendar` configuration and cache to the new
  directories by hand.
- Development and release tooling as in schnattr: `justfile` (replaces the
  `Makefile`), pinned toolchain, rustfmt, clippy and rust-analyzer settings,
  `cargo deny`, nextest, `cargo llvm-cov` coverage, a pre-commit hook, and a
  Codeberg release flow with a Homebrew formula and `install.sh`. The GitHub
  release workflow and the upstream release documents are removed.
- Dependencies: ratatui 0.30, rusqlite 0.41 (bundled SQLite 3.54.1), tokio 1.54,
  uuid 1.29, toml 1, dirs 7.
- Diagnostics go to `agendr.log` in the data directory (capped at 10 MB, with
  `agendr.log.1`). `AGENDR_LOG` sets the filter. The variables `AGENDR_DEBUG`,
  `AGENDR_DEBUG_PIPELINE`, `AGENDR_DEBUG_IDENTITY`, `AGENDR_DEBUG_UI` and
  `AGENDR_DEBUG_PIPELINE_DATE` are removed. The TUI no longer writes diagnostics
  over the screen.
- The command line uses clap. `agendr --help` lists the commands. An unknown
  argument is now an error with exit code 1 and no longer starts the TUI.
  `--mock` also works before a command (`agendr --mock doctor`).
- The header bar with the brand, the view tabs and the sync state is removed.
  The views have no border and start at the top row. The status line shows
  the view and its date range (from 98 columns), the calendar count (from 122
  columns) and the sync state at its right end. The sidebar shows its title
  as its first line and only a right separator. The keys and the command
  palette still switch the view.
- agendr uses the ANSI colors of the terminal. The views, the sidebar, the status
  line and the popups show the terminal background. The lines use the terminal
  foreground. The selection, today and the all-day bands reverse the terminal
  colors. The `theme` key is removed, and there is no `[colors]` table. A
  configuration with `theme` stops at startup and names the key. Calendar
  colors still come from the calendars.
- Week numbers always show. The month grid keeps its week column, and the Day
  and Week views show the ISO week in the corner above the time labels. The
  `show_week_numbers` key is removed. A configuration that still has it stops
  at startup and names the key.
- The Day and Week views fit the hours between `timeline.day_start` and
  `timeline.day_end` (08:00 to 21:00 by default) onto the screen, like "Day
  starts at" and "Day ends at" in Calendar.app. The row height zooms between
  10 and 60 minutes per row. The timeline starts at the day start, or earlier
  when the rows up to midnight leave spare rows. The smart focus on the
  densest cluster of events is removed. PgUp and PgDn scroll through the rest
  of the day.

### Added

- An event box in a time grid shows the title in bold, then the start and the
  end time. The lines of the location and the lines of the notes follow in the
  rows that are free. If an overlap splits a box into parts, the text goes on
  in the next part.
- The side edges of an event box are one eighth of a cell wide. Two boxes side
  by side keep a gap of a quarter cell, not a full black column.
- A selected event box has wide edges of half a cell and the partner of its
  theme color: the bright variant of a normal color, or the normal variant of a
  bright color.
- The Month shows only the weeks of the selected month, with the month name in
  a block on top. The days of other months stay empty, and a move out of the
  month shows the whole next or previous month. `Enter` in the Fortnight and in
  the Month opens the seven days of the selected day, as in the Year.
- The selected event box takes the full width of its day and covers the events
  under it. While an event is selected, the other boxes show only their titles.
- The calendars take red and green last. Red marks today, and green marks the
  enabled calendars. If the eight other theme colors are taken, the next
  calendar gets red or green.
- A word that is wider than its row breaks: after a `-` or a `/` of the word,
  else between two syllables with an added `-`. A rule finds the syllables of
  German and English words without a dictionary, so a compound word can get an
  odd break. The Month shows no details.
- The mouse wheel scrolls the Details and Help popups.
- A timed event drops on a month cell. It keeps its start time and its duration,
  also across a DST change. A multi-day event keeps the day that you grabbed.
- A drag shows a ghost in the all-day lanes and on the month cells, as for
  timed events. The preview box moves to the bottom when it covers the ghost.

### Fixed

- `j`, `k` and `Tab` in the day levels walk the events of the selected day in
  the order of the screen. Before, all-day events with one start, such as many
  birthdays on 1 January, got a selection order by ID, and the focus jumped up
  and down.
- A location with a line break shows each line in its own row in the Details
  popup. The Agenda row joins the lines with a comma.
- An event box hides the grid and the line of the current time below it.
- A keyboard day move of an event that crosses a DST change keeps its duration
  instead of failing.
- The cache search matches the calendar title, also after a rename, like the
  search in the app.
- `agendr cache prune` shrinks the cache file with a VACUUM and reports the real
  size. If the VACUUM fails, the prune still succeeds and names the error.
- Details shows each line of a multi-line note in its own row.
- Quick Add shows its preview at 80x24, and the preview follows
  `time_format = "12h"`.
- The Help scroll stops at the end of its text, like the Details scroll.
- A timed drag back to its start no longer paints the ghost over the event.
- A calendar create without calendar access reports the same permission error as
  the other calendar actions.
- A fetch for calendars that no longer exist returns no events instead of all
  events.
- A call after a helper version mismatch fails at once instead of after 30 s.
- Undo and redo say why an event without a provider identity cannot change yet,
  and keep the step.
- The keyboard move and resize keep the time of an event in the repeated hour of
  a DST fall-back night.
- Quick Add weekly repeats store the weekday of the start date, as Calendar.app
  does. The event form can edit the rule after Ctrl-E.
- The calendar details popup shows "account · provider" as Source, like the
  metadata pane.
- Undo restores the right event after quick consecutive moves.
- A late save reply no longer closes a newer editor. A late calendar reply no
  longer closes a newer form or jumps to the Calendar Manager.
- The all-day switch of an existing event saves, and the form shows dates.
- Tab and Esc leave the Alerts field of an all-day event.
- The repeat end date keeps the occurrence on that day.
- `/calendar:` matches EventKit IDs and calendar titles.
- The mouse and the wheel no longer act on the grid behind an open popup.
- A plain click on an event selects it without an error, also after a small
  jitter and on a read-only calendar. A drag keeps the offset of the grabbed
  row, and a drop onto the rows of the event itself moves it.
- A long event answers a click only where it is drawn. Long-event labels in
  the Day view no longer overlap.
- A click on a padding cell of the month grid loads the events of that month.
- The sidebar, the Calendar Manager list and long typed form values scroll to
  keep the selection or the cursor end visible.
- The delete popup names the event that it deletes.
- Week numbers follow the ISO rule for Sunday rows and the rolling week.
- Emoji sequences have the same width as ratatui draws them.
- Alt-h and Alt-l keep the wall-clock time across a DST change.
- A date change of an all-day event works with the real helper. The helper
  read other JSON keys than agendr sent.
- Updates keep monthly and yearly recurrence details, also after a change of
  the interval or the end.
- Updates keep floating time zones and empty titles.
- Updates write availability only when it changed. A value that the calendar
  does not support gives an error.
- A helper with another protocol version no longer restarts in a loop, and a
  helper that crashes at launch restarts with a growing delay.
- The permission request no longer times out before the dialog.
- A cache window longer than 4 years no longer drops the events after year 4.
  agendr fetches the window in chunks of at most 3 years.
- `agendr cache prune` clips a fetched range at the window edge, so agendr fetches
  the pruned part again.
- A calendar change updates the ranges outside the cache window that agendr
  showed before. At startup, agendr fetches such ranges again on the next view.
- The `o` key in Details opens only http, https and mailto links.
- Quick Add: a title word with a colon, such as "re:", is no longer an invalid
  time. Only a word that starts with a digit is a time.
- Quick Add: `/alert:-5m` is invalid instead of an alarm after the start.
- A calendar error with the code `permission_denied` sets the backend state
  to permission denied, like the service code.
- The cache recovery notice names the quarantined files.
- Calendar rename, color change and delete errors name the right action.
- Errors of the calendar capabilities, the calendar sources and the cache
  reach the status line instead of silent drops.
- Hex colors accept only `#` and six hex digits (`#+f+f+f` was valid).
- A failed terminal setup restores the terminal.
- Command output to a closed pipe (`agendr doctor | head -1`) ends with exit
  code 0 instead of a panic.
- Local midnight and new events in a DST gap no longer panic.
- Quick Add `/alert:` with a non-ASCII unit or a very large count no longer
  panics. It shows "Invalid alert value".
- A cache search with a limit of 0 returns no events.
- A save that you confirm while the discard question is open closes the
  editor too. Before, the question stayed open over an editor with no form.
- A pending delete or recurring-scope question keeps its target when another
  event change completes. Before, its confirm said "Event no longer exists".
- In the Month view, Tab and Shift-Tab select the events of a cell in the
  order that the cell shows them.
- A status message expires after 8 s also when the system clock moves back.
- An event that ends at 00:00 no longer shows on the next day.
- A refresh removes a deleted zero-length event at the start of the range.
- An RSVP or attendee request that EventKit cannot do keeps the message of
  the helper ("RSVP in Calendar.app").
- A protocol mismatch names both versions and the fix ("Run `just build` or
  reinstall agendr") instead of Rust debug text.
- The offline backend reports its Disconnected state to every subscriber.
- The command palette shows its query line.
- Small terminals: the month and week views show a short "needs more space"
  message.
- Modals stay above the footer, long bottom hints drop their first items, and
  the event form scrolls to the selected field.
- The calendar details keep a space after each label, and the Calendar Manager
  and the help no longer say "read-only".
- The help aligns its key column and lists every binding (`gd gw gm ga`,
  `J`/`K`, `Space`, `[`/`]`, `q`, `Esc`).
- A drag shows a ghost at the target slot and no internal event ID.
- The edit form selects the weekday of a weekly event from the mock data.

## 1.0.5 — 2026-10-01

### Fixed

- Fixed Agenda Today navigation so pressing `t` visibly anchors the viewport
  at today's local date, preventing a previously selected future occurrence
  from scrolling the list away from Today.
- Today preserves stable event selection only when the occurrence belongs to
  Today and fits within the initial viewport; otherwise focus is cleared safely.
- Normal Agenda navigation resumes ordinary scrolling after the Today jump.
- Added deterministic state and rendered-buffer regressions covering past and
  future navigation anchors, future selection, visible Today selection,
  continuation rows, dense Today overflow, and subsequent navigation.

## 1.0.4 — 2026-09-29

### Fixed

- Restored `t` as the canonical Today shortcut in Day, Week, Month, and Agenda.
- Removed the temporary Agenda-only `.` alias so the key behaves consistently
  across all calendar views.
- Today navigation now preserves the selected occurrence by stable event ID
  when it remains visible and safely clears focus otherwise.
- Added deterministic cross-view regression coverage for Today navigation and
  text-input handling.

## 1.0.3 — 2026-09-28

### Fixed

- In Agenda, `.` now returns to today's local date through the existing Today
  action. Selection is restored by stable event ID when still visible, and
  cleared safely otherwise.
- Agenda lists multi-day timed events under every overlapping local day.
  Continuation rows use `↳ cont.` and preserve the original concrete event
  identity, keeping simultaneous events independently selectable.
- Added regression coverage for simultaneous events, consecutive recurring
  occurrences, cache persistence, reordered snapshots, exclusive-midnight
  handling, DST, buffer rendering, and Today navigation.

## 1.0.2 — 2026-08-25

### Fixed

- Month and Agenda no longer jump back to a multi-day event's historical start
  date when restoring selection or switching views.
- Kept `active_date` as the authoritative navigation and view anchor across
  Day, Week, Month, and Agenda startup and cross-view transitions.
- Made timeline regression fixtures use local wall-clock semantics, so they
  pass consistently in both UTC and Europe/Berlin CI environments.

## 1.0.1 — 2026-08-25

### Highlights

- Fixed EventKit recurring-occurrence identity handling so distinct generated
  occurrences are retained through cache refreshes and remain separately
  selectable.
- Added cache schema v3 migration support for the corrected occurrence data.
- Polished Day, Week, Month, and Agenda presentation, including dense-event
  readability, explicit Month overflow, and stable cross-view selection.
- Improved Details/editor modal return behavior, keyboard discovery, Help, and
  footer hints.
- Hardened configuration validation, helper discovery and Homebrew runtime
  packaging diagnostics, doctor permission health reporting, and terminal
  cleanup after partial initialization failures.
- Corrected public release metadata and repository-owner links.

## 1.0.0 — 2026-08-24

First public release of Terminal Calendar, a keyboard-first macOS calendar
client backed by Apple's EventKit.

### Installation

#### Homebrew (recommended)

```sh
brew tap dmshvedchenko/tui-calendar
brew install tui-calendar
tui-calendar
```

Terminal Calendar requires macOS Calendar permission on first launch. The
Homebrew formula bundles the native EventKit helper beside the executable.

### First run

1. Allow Calendar access when macOS prompts, or enable Terminal Calendar in
   **System Settings → Privacy & Security → Calendars**.
2. Verify the installation and its native helper:

   ```sh
   tui-calendar doctor
   ```

3. For an offline/mock-only diagnostic, run:

   ```sh
   tui-calendar doctor --mock
   ```

### Troubleshooting

- **Calendar permission:** enable Terminal Calendar in **System Settings →
  Privacy & Security → Calendars**, then run `tui-calendar doctor` again.
- **Helper or IPC issue:** `tui-calendar doctor` checks the executable, the
  bundled EventKit helper, IPC connectivity, and local cache state.
- **Cache recovery:** a corrupted cache is quarantined automatically and data
  is reloaded from EventKit. No macOS calendar events or calendars are
  deleted; only disposable local cache files are moved aside.

### Highlights

- Native EventKit integration for configured iCloud, Google, Exchange, CalDAV,
  local, subscribed, and birthday calendars.
- Day, rolling Week, Month, and Agenda views with keyboard-first navigation,
  command palette, search, details, and Calendar Manager workflows.
- Safe event create, edit, duplicate, delete, and move flows, including
  explicit This Event / Future Events handling for recurring events.
- Native recurrence representation, preserved unsupported recurrence data, and
  alarm editing that protects provider-specific or lossy alarm data.
- Trusted all-day calendar-date handling across create, update, duplicate,
  cache, search, recurrence, and drag/drop paths.
- Offline-first SQLite cache with schema migrations, integrity checking,
  corruption quarantine, and visible-range loading.
- Typed IPC v2 errors, helper crash/protocol recovery, and a reconnecting
  EventKit helper boundary.
- Provider-confirmed, bounded Undo/Redo for safe non-recurring mutations.
- Mouse/pointer drag/drop as another entry point to the existing safe movement
  workflow; no optimistic local mutation is used.

### Distribution

- Release builds package `tui-calendar` in `bin/` and the native
  `tui-calendar-service` helper in `libexec/tui-calendar/`.
- Homebrew distribution is available through
  `dmshvedchenko/tui-calendar`.
