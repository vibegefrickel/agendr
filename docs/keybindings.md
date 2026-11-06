# Keyboard reference

## Navigation

agendr has one timeline and a zoom. A selected day is always set, and every key moves that day,
moves the selected event of that day, or changes the zoom. The levels are the Agenda of the
selected day, 3 to 11 day columns in steps of two, the Fortnight, the Month and the Year.

| Key | Action |
| --- | --- |
| `+` / `=` | Zoom out: Agenda, 3, 5, 7, 9 and 11 days, Fortnight, Month, Year |
| `-` | Zoom in |
| `h` / `l`, `←` / `→` | Previous / next day. Year: the cell left / right on the screen, at the end of a row the next row, also across a month border |
| `j` / `k`, `↓` / `↑` | Agenda and day levels: previous / next event of the selected day, in the order of the screen: the all-day lanes from top to bottom, then the timed events. Fortnight and Month: one week back / forward. Year: the cell above / below on the screen, in the same column, also across a month border |
| `Tab` / `Shift-Tab` | Next / previous event of the selected day (not in the Year) |
| `H` / `L` | Previous / next window: n days, a fortnight, a month or a year |
| `gg` / `t` | Jump to today |
| `PgUp` / `PgDn` | Scroll the time grid of the day levels and both grids of the Fortnight |
| `Enter` | Open the details of the selected event. In the Fortnight, the Month and the Year: show seven days from the selected day |

A level is reachable only when the terminal can show it. `+` skips the levels that do not fit.
When no larger level fits, the status line says so. After a resize, agendr zooms in until the
level fits again.

The day levels start at the selected day. The Fortnight shows two stacked seven-day time grids
with a stable start. When the selected day leaves the two weeks, the grids move.

The Month shows only the weeks of the selected month, from the configured week start, with the
month name in a block on top. The days of other months stay empty. A move out of the month shows
the next or the previous month.

The Year shows the year in a block on top and twelve small months. It shows no events and
selects a day. In the Agenda, `t` returns to today, and the first rows belong to today until
the next move.

Today shows in red in every level:

- The time grids give the column of today a dark red shade. Its header shows `▶ WED 14 ◀`.
- A fat red line with `NOW` in the middle crosses the column of today at the current time. It
  stays above the events. A thin red line marks the same row in the other days.
- The Month gives the cell of today the dark red shade and a red date row.
- The Year shows today as a red block.
- The Agenda header of today starts with a red `TODAY` block.

An event box in a time grid shows the title in bold, then the start and the end time. If the
times fit on the last row of the title, they stay there. The lines of the location and the lines
of the notes follow in the rows that are free. If an overlap splits a box into parts, the text
goes on in the next part. A word that is wider than its row breaks between two syllables with
a `-`. The Details popup shows all other fields. The Month shows only the time and the title of
an event.

The selected event box has wide edges and the partner of its color: the bright variant of a
normal color, or the normal variant of a bright color. It takes the full width of its day and
covers the events under it. While an event is selected, the other boxes show only their titles.
A click on the selected box reaches the selected event. To reach an event under it, use `Tab`
or `j` and `k`.

## Events

| Key | Action |
| --- | --- |
| `n` | Create an event |
| `i`, `a` | Open the insert line for the selected day (INSERT mode) |
| `e` | Edit selected event |
| `d` | Delete selected event or recurring scope |
| `D` | Duplicate selected event into the editor (without recurrence/attendees) |
| `u` | Undo the last confirmed reversible event action |
| `Ctrl-R` | Redo the last successfully undone event action |
| `Alt-h` / `Alt-l` | Move the selected event one day backward / forward; recurring events request a scope |
| `Alt-j` / `Alt-k` | Move selected timed event later / earlier by configured step; recurring events request a scope |
| `J` / `K` | Extend / shorten selected non-recurring event by configured step |
| `Enter` | Open event details |
| `o` | Open the event URL or location in macOS |
| `Tab` / `Shift-Tab` | Next / previous field in the event editor |
| `Ctrl-S` | Save the event editor |

When the event editor focus is on a safely editable **Alerts** field:

| Key | Action |
| --- | --- |
| `a` | Open relative-alarm presets (including Custom) |
| `j` / `k`, `↓` / `↑` | Select an alarm or preset |
| `Enter` | Select a preset or edit the selected alarm |
| `d` | Delete the selected alarm |
| `Esc` | Cancel a preset/custom edit without changing alarms |

Structured alarm editing supports basic relative alarms only. Absolute and
provider-specific alarms are displayed as protected and remain untouched when
other event fields are saved.

For a recurring event, `e` and `d` first open a scope prompt: `1` edits or
deletes **This occurrence**, `2` applies to **This and future events**, and
`Esc` cancels. **Entire series** is intentionally not exposed yet.

## Calendars and system

| Key | Action |
| --- | --- |
| `c` | Toggle/focus the calendar sidebar |
| `gc` | Open Calendar Manager |
| `:` | Command palette |
| `Space` | Show / hide the selected calendar |
| `/` | Global search |
| `r` | Refresh from EventKit |
| `R` | Authoritatively refresh the visible range (retry a failed load) |
| `[` / `]` | Select previous / next calendar in the sidebar |
| `Space` (sidebar) | Toggle local calendar visibility |
| `?` | In-app keyboard reference |
| `q` | Quit or close a panel |
| `Esc` | Cancel / close a panel |

## Command palette

Press `:` to search and run common actions without leaving the keyboard:
create or insert an event, edit/duplicate/delete the selected event,
undo or redo a confirmed reversible action, search, go to today or a specific
date, zoom in or out, refresh, or open the calendar sidebar. Event mutations reuse their normal editor, recurring-scope, and
confirmation flows. Entries that need a selected writable event remain visible
but disabled with a reason; `Enter` never bypasses those protections.

Palette rows show the effective equivalent key when one exists. The palette,
keyboard, and Details actions all invoke the same `UserAction` workflow;
disabled rows are informational and cannot execute.

## In-app Help and the bottom bar

Press `?` in normal calendar browsing to open the scrollable Help overlay. Use `j` / `k` or
arrows to scroll, `PageUp` / `PageDown` to move a page, `Home` / `End` to jump, and `?`,
`Esc`, or `q` to return. The Help lists every key.

The bottom bar has two rows and no border, like the status line and the command line of vim.
The status bar has a ground across the width. It shows, from left to right:

- the mode block: `NORMAL`, `INSERT`, `SEARCH`, `COMMAND`, `DATE`, `DETAILS`, `EDIT`, `HELP`,
  `CALENDARS` or `CONFIRM`, one letter below 60 columns,
- `sel Fri 6 Nov` when the selected day is not today, with the year when it differs,
- `NEXT: 14:00 Treffen mit Horst` for the first event within seven days,
- at the right edge the zoom level (`FORTNIGHT`), the date with the time, then the sync state.
  A range or backend state replaces the sync state.

When the bar is short, the sync state goes first, then the last middle groups, then the time.
The zoom level stays. The message line under the bar shows `❯ ` with the typed query of the palette, the
search or the date jump, else a notice or an error. While a query shows, the notice or the
error moves into the bar as its own group.

Overlays retain their caller context. `Esc` cancels a child overlay and returns
to its immediate parent—for example, Command Palette → Go to date → `Esc`
returns to the palette, and Event Details → Edit → `Esc` returns to the same
details view with its selection and scroll position intact. A dirty editor
still opens the existing discard prompt; `Esc` there returns to the editor.

Details and editor workflows retain a short-lived concrete occurrence anchor.
The anchor uses the displayed event's stable `Event.id` for UI focus, while
provider ID, calendar ID, and the canonical occurrence start remain mutation
lookup data only. Snapshot refreshes and reconnects therefore restore the same
occurrence rather than a row at the old numeric index. A late mutation response
is scoped to the editor session that started it and cannot close a newer form.

## UI action dispatch

Keyboard shortcuts, Command Palette entries, and Event Details actions all
produce the same internal `UserAction` before entering existing workflows.
The dispatcher validates the stable event identity and then invokes the
established editor, recurrence-scope, delete-confirmation, search, or view
transition. Future mouse and context-menu controls must use this same boundary;
they do not call mutation workflows directly.

## Event movement internals

`UserAction::MoveEvent` carries either timed start/end instants or a trusted
all-day `[start_date, end_date_exclusive)` range. Timed moves must preserve the
original duration. All-day moves preserve their calendar-date span and use
`EventTimeMutation::ReplaceAllDay`; they never derive dates from elapsed UTC
seconds. Legacy all-day events without trusted date metadata are rejected until
they can be refreshed. Recurring moves use the existing This Event / Future
Events scope prompt.

## Calendar grid hit testing

Day, week, and month layouts have a pure screen-geometry contract for future
pointer controls. Hit testing maps a terminal coordinate to an existing event,
a local-calendar all-day date, a local-calendar timed slot, an empty month
cell, or outside the calendar. It performs no selection or mutation; any later
move or edit still enters through `UserAction` and the established permission,
recurrence-scope, and temporal-safety checks.

## Drag session internals

The future pointer adapter has three deliberately separate responsibilities:
hit testing answers **where** the pointer is; a `DragSession` records **what**
event is being previewed; and `UserAction::MoveEvent` answers **which safe
operation** should run. `DragSession` owns the renderable preview state. It
never sends a backend request. Its drop operation only returns an action after
rechecking that the event still exists, is writable, and has a compatible timed
or trusted all-day target.

## Pointer input boundary

Terminal-specific mouse and focus events are translated at the outer input
boundary into provider-neutral `PointerEvent` values before application state
sees them. The application therefore does not depend on Crossterm mouse types:

`terminal input → PointerEvent → application state`

Primary-button press, move, release, and cancel now drive only the local drag
session through calendar hit testing. Release is another source of the existing
`UserAction::MoveEvent` workflow, so it uses the same permission, recurring
scope, authoritative-refresh, and failure handling as keyboard movement.
There is no optimistic local move. The internal undo/redo foundation records
only provider-confirmed, non-recurring event mutations at this boundary; it
does not yet expose key bindings. Recurring series/split operations are left
out until EventKit can offer a safe reversible identity contract. Existing wheel navigation
remains mapped through the same neutral event model.

## Internal undo/redo foundation

`UserAction::Undo` and `UserAction::Redo` are dispatched by `u` (undo) and
`Ctrl-R` (redo). A mutation creates an `UndoRecord` only after the worker has
received a successful provider response; failed requests never enter history.

The first bounded history layer supports non-recurring creates, updates
(including typed timed and trusted all-day moves), and deletions where the
original event can be recreated without protected alarms. Redo is likewise
confirmed by the provider before the record returns to the undo stack.

Recurring `thisEvent`/`futureEvents` mutations are deliberately excluded for
now. EventKit may split a series and change identities without offering an
atomic revision/precondition suitable for safe reversal. All-day records use
their floating `[start_date, end_date_exclusive)` values, and protected alarms
use `AlarmMutation::Preserve` for reversible updates.

History is cache-backed and is rechecked against the latest authoritative
snapshot before issuing an inverse command. If an event was deleted externally
or its calendar became read-only, the inverse is not sent and its record stays
available for a later retry after refresh. EventKit offers no atomic
compare-and-save revision token, so an externally modified event can still be
changed by a later accepted inverse; the provider response and subsequent
authoritative refresh remain the source of truth. The application does not
claim conflict-free offline undo.

The Calendar Manager displays calendar visibility, color, source, stable ID,
per-calendar permissions, and helper capabilities. When the backend advertises
calendar creation support, `c` opens the Create Calendar form. When the
selected calendar permits metadata changes and the backend supports rename,
`e` opens the Rename Calendar form. `C` opens the Color form when metadata
changes are permitted. `d` opens a cancel-by-default destructive confirmation
only when the selected calendar explicitly permits deletion and the backend
advertises it.

| Key | Action |
| --- | --- |
| `c` (Calendar Manager) | Create calendar when supported by the backend |
| `e` (Calendar Manager) | Rename the selected calendar when permitted and supported |
| `C` (Calendar Manager) | Change the selected calendar color when permitted and supported |
| `d` (Calendar Manager) | Open destructive calendar deletion confirmation when permitted and supported |
| `Tab` / `Shift-Tab` | Next / previous Create Calendar field |
| `←` / `→` | Choose an explicit source by stable source ID |
| `Ctrl-S` | Submit Create Calendar |

Mouse-wheel scrolling is supported, but no feature requires a mouse.
The wheel scrolls the Details and Help popups by one line, like `j` and `k`.
The Details scroll stops at the same limit as the keys. Other popups ignore the wheel.

A drag moves an event. In the Month grid, a drop on another cell moves the event by the
days that the pointer moved, also when you grab a multi-day event on a later day. A timed
event keeps its start time and its duration.

## Recurrence editor structure

The structured event editor derives its visible recurrence fields from the
current rule: weekly rules add **Days**, while supported rules add **Ends**.
The **End date** and **Occurrences** rows appear only for their respective end
conditions. These rows are currently structural placeholders; editing their
values is intentionally introduced separately.

Structured recurrence is materialized through one validation boundary before
persistence: `RecurrenceEditorData → RecurrenceRule`. It preserves the base
frequency, interval, and weekly days while requiring a valid end date or a
positive occurrence count for the selected end condition.

## Insert line (INSERT mode)

`i` or `a` opens one input line for the selected day. The line never holds a date. The grammar is:

```
[HH:MM[-HH:MM]] title [@ location] [/ notes] [IN calendar]
```

| Key | Action |
| --- | --- |
| `Enter`, `Ctrl-S` | Save the event on the selected day. If the line is not ready, the status line shows the first warning |
| `Ctrl-E` | Open the full editor with the parsed values |
| `Esc` | Cancel |
| `Backspace` | Delete the last character |

Time shapes: `9`, `09`, `9:30`, `09:30`, `9-10:30`, `14-16`, `9:30–11`, `22-24`. A line
without a time creates an all-day event. A start without an end uses
`event.default_duration_minutes`. A range can end at `24:00`. `@` starts the location, and
`/` starts the notes, also at the start of a word (`@Cafe`). `IN` in uppercase, as a separate
word, starts the calendar name. A lowercase `in` stays text. A later marker of a kind that
already started stays text. The calendar name matches a part of a calendar title, and an exact
title wins. A timed event gets the default alarm of the full editor.

## Search filters

Search is offline-first: it searches cached events only and never triggers an
EventKit fetch while typing. Text matches title, notes, location, and attendee
metadata case-insensitively with Unicode-aware whitespace normalization.
Optional deterministic filters are `/calendar:<id or title>` (case does not
matter),
`/location:Munich`, `/attendee:Ada`, `/from:2026-09-01`, `/to:2026-09-30`,
`/all-day:true|false`, and `/recurring:true|false`. Quote values containing
spaces, for example `/attendee:"Ada Lovelace" planning`. Calendar filtering
uses the stable calendar ID rather than its display title. `Enter` jumps to the
cached event; `Shift-Enter` opens its details.
