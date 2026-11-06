# Zoom plan: one timeline, sixteen zoom levels

Status: every phase is merged as of 2026-11-05. The Fortnight shows two stacked time grids, not
mini agenda cells (decision 6). The status bar follows the vim status line of the schnattr
project. `docs/todo.md` lists the follow-ups.

This plan replaces the four views (Day, Week, Month, Agenda) with one timeline and a zoom. It
also replaces Quick Add with an insert line that always acts on the selected day. The work runs
in three phases with herdr worktree workers. Each phase ends with a merge into `main`.

## 1. Concept

agendr has one state: a selected day and a zoom level. This is the NORMAL mode. Every key moves
the selected day, moves the selected event of that day, or changes the zoom. The INSERT mode
opens one input line. That line creates an event on the selected day.

The selected day is today at the start. A move keeps the selected day in the view. The view
starts at the selected day on the rolling levels, and it aligns to the calendar on the grid
levels.

### Zoom levels

| Level | Name | Shows | Window | Alignment |
| --- | --- | --- | --- | --- |
| 0 | `Agenda` | The events of the selected day as a centered list | 1 day | The selected day |
| 1 | `Days(3)` | Three day columns with the time grid | 3 days | Starts at the selected day |
| 2 to 5 | `Days(5)`, `Days(7)`, `Days(9)`, `Days(11)` | Two more day columns per step, as far as the width allows | 5 to 11 days | Starts at the selected day |
| 13 | `Fortnight` | Two stacked time grids of seven days, with a muted rule between them | 14 days | A stable start at a week start. The grids move only when the selected day leaves them |
| 14 | `Month` | Six week rows, each cell is a mini agenda of its day | 6 weeks | The configured week start |
| 15 | `Year` | Twelve small months, no events | 1 year | January to December |

`+` and `=` zoom out by one level. `-` zooms in by one level. The levels do not wrap. The Year
level is a day selector. `Enter` in the Year level zooms to `Days(7)` from the selected day.

The start zoom is `Days(7)`. There is no config option for it.

### A level is reachable only when the terminal can show it

Each level has a minimum size. `+` moves to the next level that fits. If no larger level fits,
`+` does nothing and the status line says "The terminal is too small for the Year level". After
a resize, if the current level no longer fits, agendr zooms in to the nearest level that fits.
The minimum sizes:

| Level | Minimum columns | Minimum rows |
| --- | --- | --- |
| `Agenda` | 40 | 12 |
| `Days(n)` | 7 + 6n (the time label plus n columns of 6) | 12 |
| `Fortnight` | 49 (7 + 7 × 6) | 2 × 7 + 1 |
| `Month` | 7 × 10 | 6 × 4 + 3 |
| `Year` | 3 × 23 (three months per row) | 4 × 9 + 3 |

`Zoom::fits(zoom, width, height) -> bool` holds the rule in one place. The layouts and the key
handler read it. The numbers are a start. A worker can change a number when the layout needs it,
and the report says so.

### A grid cell is a mini agenda

The Month level draws a day grid. A cell shows the day number, then
the all-day events, then the timed events with the start time before the title, for example
`09:00 Stand-up`. The all-day events come first on every level: in the agenda list, in the
all-day lanes of the time grid and in the grid cells. When the rows of a cell are not enough,
the last row shows `+N more`.

`Days(1)` stays representable in the code, because the `debug-events` renderer layer and many
tests measure a single wide day column. No key reaches it.

### Keys of the NORMAL mode

| Key | Agenda | Days(n) | Fortnight, Month | Year |
| --- | --- | --- | --- | --- |
| `h` / `l`, `←` / `→` | day -1 / +1 | day -1 / +1 | day -1 / +1 | day -1 / +1 |
| `j` / `k`, `↓` / `↑` | event next / previous | event next / previous | day +7 / -7 | day +7 / -7 |
| `Tab` / `Shift-Tab` | event next / previous | event next / previous | event next / previous | no action |
| `H` / `L` | day -1 / +1 | day -n / +n | -14 / +14 days, -1 / +1 month | year -1 / +1 |
| `+`, `=` / `-` | zoom out / in | zoom out / in | zoom out / in | zoom out / in |
| `gg`, `t` | today | today | today | today |
| `Enter` | details | details | details | zoom to `Days(7)` |
| `i`, `a` | insert line | insert line | insert line | insert line |
| `n` | full editor | full editor | full editor | full editor |
| `PgUp` / `PgDn` | no action | scroll the time grid | Fortnight: scroll both grids. Month: no action | no action |

"Event next / previous" moves the selected event among the events of the selected day. The
events of a day are the all-day events first, then the timed events by start. The other keys
(`e`, `d`, `D`, `u`, `Ctrl-R`, `Alt-hjkl`, `J` / `K`, `o`, `c`, `[`, `]`, `/`, `:`, `r`, `R`,
`?`, `q`) keep their meaning.

The keys `gd`, `gw`, `gm`, `ga` and the palette commands Day, Week, Month and Agenda go away.
The palette gets "Zoom in" and "Zoom out".

### The insert line

`i` or `a` opens a one-line input under the title "New event on Thursday, 5 November 2026". The
line never parses a date. The date is the selected day. The grammar is:

```
[HH:MM[-HH:MM]] title [@ location] [/ notes] [IN calendar]
```

- A leading time sets the start. A range sets the end. A start without an end uses
  `event.default_duration_minutes`. A line without a time creates an all-day event.
- `@` starts the location. `/` starts the notes. `IN` (also `in`, as a separate word) starts
  the calendar name. Each part runs to the next marker or to the end of the line.
- The calendar name matches by case-insensitive substring over the writable calendars. One match
  selects the calendar. Several matches show a warning with the names. No match is an error.
  Without `IN`, the first writable calendar is used.
- The preview under the line shows the parsed time, the title, the location, the notes and the
  calendar. `Enter` saves. `Esc` cancels. `Ctrl-E` opens the full editor with the parsed values.

Examples:

```
14:00 Treffen mit Horst @ Ort / Pulli mitbringen IN privat
9-10:30 Standup IN work
Geburtstag Anna
```

Quick Add (`a`, the `#calendar`, `/repeat:` and `/alert:` tokens, the date words) goes away.
The full editor keeps the recurrence and the alarms.

## 2. Architecture decisions

- `src/app/zoom.rs` holds `Zoom` with the variants `Agenda`, `Days(u8)`, `Fortnight`, `Month`
  and `Year`, plus `zoom_in`, `zoom_out`, `window_days` and `level`. `App.view: View` becomes
  `App.zoom: Zoom`.
- `view_date_range` and `navigate_period` match on `Zoom`. `RangeReason` keeps its variants and
  gets a mapping: Agenda and `Days(1)` give `VisibleDay`, `Days(n)` gives `VisibleWeek`,
  Fortnight and Month give `VisibleMonth`, Year gives `VisibleMonth` for the month of the
  selected day.
- The month grid becomes a day grid with a start date and a row count (`DayGridLayout`). The
  Month level uses 6 rows from the aligned week start. The Fortnight level draws two
  `TimelineLayout` grids with one shared viewport, and its hit geometry holds one time grid for
  each week. A press on a cell or an event selects its day without a shift of the grids.
- `Zoom::fits` gates the zoom keys and the resize. The key handler and `sync_timeline_viewport`
  (the one bridge from the frame size to the state) read it.
- The timeline layout takes its days from `Zoom::Days(n)`. `compact_week_labels` becomes a
  width rule, not a day-count rule.
- The agenda layout lists the events of the selected day only. The old 60-day agenda goes away.
- The Year level gets `src/layout/year.rs` and `src/ui/year.rs`. The hit geometry gets a
  `CalendarHitGeometry::Year` variant with day cells. A click selects the day.
- The insert line gets `src/insert_line.rs` (the parser, pure), `src/app/insert_line.rs` (the
  modal, the save) and `src/ui/modals/insert_line.rs` (the popup). `Modal::InsertLine(String)`
  joins the modal enum. The save path reuses `EventDraft` and `App::dispatch`.
- The config drops `default_view`. The config rejects unknown keys, so the maintainer removes
  the line from the Dotfiles config before the first start of the new binary.

## 3. Phases and workers

Phase 1 runs alone, because it changes the central files. Phase 2 runs four workers in parallel
on disjoint files. Phase 3 runs alone again. The orchestrator updates the docs after each merge.

### Phase 0: the maintainer

1. Commit the box change (the 44 uncommitted files) and this plan.
2. Remove `default_view = "week"` from the Dotfiles config.
3. Commit `.claude/merge-check` with `just check`, so that every merge runs the full check.

### Phase 1: `zoom-core` (one worker, tier heavy)

Goal: agendr starts with the zoom instead of the views, and every level draws something.

- Add `src/app/zoom.rs`. Replace `View` with `Zoom` in the app, the layout, the UI, the CLI and
  the tests. Remove `default_view` from the config and its tests.
- Keys, palette, footer hints, the date title, the help overlay and the key hints follow the
  tables above. `Zoom::fits` gates `+` and `-` and the resize.
- The Agenda level draws the existing agenda with the 1-day range. The Days levels draw the
  timeline with n columns. The Fortnight level draws the day grid with 2 rows. The Month level
  draws the day grid with 6 rows. The Year level draws a placeholder text from `src/ui/year.rs`.
  The Year hit geometry returns an empty cell list from `src/layout/year.rs`.
- Add the seams for phase 2 with their final signatures:
  - `src/insert_line.rs`: `parse(input, context) -> InsertLineParseResult` with a result that
    only reports "Insert line is not ready yet".
  - `src/app/insert_line.rs`: `begin_insert_line`, `handle_insert_line`, `insert_line_preview`.
  - `src/ui/modals/insert_line.rs`: `draw_insert_line`.
  - `Modal::InsertLine(String)`, the `i` key and the palette command "Insert event" call them.
  - Quick Add stays on `a` until phase 3.
- Snapshot fixtures render the levels Agenda, Days(3), Days(7), Days(11), Fortnight, Month and Year. The
  PTY tests use `+` and `-` instead of `g` + letter.
- Done when `just check` passes and the report lists the doc notes for `docs/keybindings.md`,
  `README.md`, `AGENTS.md` and `CHANGELOG.md`.

### Phase 2: four workers in parallel

| Worker | Tier | Scope | Goal |
| --- | --- | --- | --- |
| `zoom-year` | normal | `src/layout/year.rs`, `src/ui/year.rs`, `src/ui/year/**`, `tests/snapshots/render_snapshots__year_*` | Twelve small months in 3 or 4 columns, today and the selected day marked, a click selects a day, the fit numbers of the level |
| `zoom-agenda-day` | normal | `src/layout/agenda.rs`, `src/ui/agenda.rs`, `src/ui/agenda/**`, `tests/snapshots/render_snapshots__agenda_*` | The centered one-day list: date title, all-day rows, timed rows with time ranges, the selection, "No events" and a scroll when the list is taller than the screen |
| `zoom-grid-cells` | normal | `src/layout/month.rs`, `src/ui/month.rs`, `src/ui/month/**`, `tests/snapshots/render_snapshots__fortnight_*`, `tests/snapshots/render_snapshots__month_*` | One mini agenda cell for the Fortnight and the Month level: all-day events first, then `HH:MM title` rows, one `+N more` rule, the fit numbers of both levels |
| `insert-line` | heavy | `src/insert_line.rs`, `src/app/insert_line.rs`, `src/ui/modals/insert_line.rs`, `tests/snapshots/render_snapshots__insert_line_*` | The parser with its tests, the preview, the save through `dispatch`, `Ctrl-E` into the full editor |

Each worker is done when `just check` passes and the new behavior has tests that fail without it.

### Phase 3: `quick-add-removal` (one worker, tier cheap)

Goal: Quick Add is gone. `a` opens the insert line.

- Delete `src/quick_add.rs`, `src/app/quick_add.rs` and `src/ui/modals/quick_add.rs` with their
  tests and snapshots.
- Remove `Modal::QuickAdd`, `UserAction::QuickAdd`, `PaletteCommand::QuickAdd` and the `a` key
  binding. Bind `a` to the insert line.
- Update the PTY tests and the snapshot list.

### The orchestrator after each merge

- Phase 1: `docs/keybindings.md` gets the two key tables above. `README.md` names the zoom and
  the insert line. `AGENTS.md` lists the new modules. `CHANGELOG.md` gets one "Changed" entry.
- Phase 2 and 3: the changelog rows and the module list.
- `docs/todo.md` gets a ticked item per phase.

## 4. Decisions

The maintainer decided these on 2026-11-05:

1. `Enter` in the Year level zooms to `Days(7)` from the selected day.
2. An insert line without a time creates an all-day event.
3. Quick Add goes away in phase 3. `a` and `i` both open the insert line.
4. The day levels step by two from `Days(3)` to `Days(11)`, below the cap of twelve columns.
   The width rule decides the last day level of a terminal.

The orchestrator decided these during phase 1:

5. In the Days levels, `j` and `k` move among the events of the selected day only.
6. The Fortnight has a stable start at a week start. The grids move only when the selected day
   leaves the shown 14 days: by one week when the date is less than a week away, else to the
   week of the date. On 2026-11-05 the maintainer reverted the mini agenda cells of the
   Fortnight: it shows two stacked time grids, like two 7-day levels.
7. The fit numbers are monotonic in the step order. The Year needs 3 × 24 columns.
8. A zoom to the Year level clears the selected event.
9. The fit numbers of the phase 2 levels stay in `src/app/zoom.rs`. The workers report their
   numbers, and the orchestrator applies them.
