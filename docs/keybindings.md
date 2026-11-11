# Keyboard reference

## Navigation

agendr has one timeline and a zoom. A selected day is always set, and every key moves that day,
moves the selected event of that day, or changes the zoom. The levels are the Agenda of the
selected day, 3 to 11 day columns in steps of two, the Fortnight, the Month, the Year and the
Years.

| Key | Action |
| --- | --- |
| `+` / `=` | Zoom out: Agenda, 3, 5, 7, 9 and 11 days, Fortnight, Month, Year, Years |
| `-` | Zoom in |
| `h` / `l`, `←` / `→` | Previous / next day. Year: the cell left / right on the screen, at the end of a row the next row, also across a month border. The order follows the screen, so `l` on 31 December can go to a November cell in the same row. Years: the previous / next year |
| `j` / `k`, `↓` / `↑` | Agenda and day levels: previous / next event of the selected day, in the order of the screen: the all-day lanes from top to bottom, then the timed events. Fortnight and Month: one week back / forward. Year: the cell above / below on the screen, in the same column, also across a month border. Years: ten years back / forward. In the first or the last decade row, the move stops at 1970 or 2069 |
| `Tab` / `Shift-Tab` | Next / previous event of the selected day (not in the Year and the Years) |
| `H` / `L` | Previous / next window: n days, a fortnight, a month, a year or ten years |
| `gg` / `t` | Jump to today |
| `PgUp` / `PgDn` | Scroll the time grid of the day levels and both grids of the Fortnight |
| `Enter` | Open the details of the selected event. In the Fortnight, the Month and the Year: show seven days from the selected day. In the Years: show the Year of the selected year |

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

The Years shows the years from 1970 to 2069, one decade in each row. It shows no events and
selects a year. `Enter` or a click on a year opens the Year of that year. The selected day keeps
its month and its day. A 29 February becomes 28 February in a common year. A year before 1970
or after 2069 moves to the nearest year of the grid, also after a date jump.

Today shows in red in every level:

- The time grids give the column of today a dark red shade. Its header shows `▶ WED 14 ◀`.
- A fat red line with `NOW` in the middle crosses the column of today at the current time. It
  stays above the events. A thin red line marks the same row in the other days.
- The Month gives the cell of today the dark red shade and a red date row.
- The Year shows today as a red block. The Years shows the current year in red.
- The Agenda header of today starts with a red `TODAY` block.

An event box in a time grid shows the title in bold, then the start and the end time. If the
times fit on the last row of the title, they stay there. The lines of the location and the lines
of the notes follow in the rows that are free. If an overlap splits a box into parts, the text
goes on in the next part. A word that is wider than its row breaks between two syllables with
a `-`. The Details popup shows all other fields. The Month shows only the time and the title of
an event.

The selected event box has wide edges and the partner of its color: the bright variant of a
normal color, or the normal variant of a bright color. It takes the full width of its day and
covers the events under it. While a timed event is selected, the other boxes of its grid show
only their titles. A selected all-day event hides nothing.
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
| `Alt-h` / `Alt-l` | Move the selected event one day backward / forward. A recurring event asks for the scope |
| `Alt-j` / `Alt-k` | Move the selected timed event later / earlier by the configured step. A recurring event asks for the scope |
| `J` / `K` | Extend / shorten selected non-recurring event by configured step |
| `Enter` | Open event details |
| `o` | Open the event URL or location in macOS (Details) |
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

The editor changes relative alarms only. It shows absolute and provider-specific alarms as
protected and keeps them unchanged on save.

For a recurring event, `e` and `d` first ask for the scope: `1` for this occurrence, `2` for
this and all future occurrences, `Esc` to cancel. agendr cannot change a whole series at once.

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

Press `:` to search and run an action: create or insert an event, edit, duplicate or delete
the selected event, undo or redo, search, go to today or to a date, zoom in or out, refresh,
or open the calendar sidebar. An event action opens the same editor, scope question and
confirmation as its key. An entry that needs a selected writable event stays visible but
disabled, with a reason.

A palette row shows its key when one exists. A disabled row shows its reason and does nothing
on `Enter`.

## In-app Help and the bottom bar

Press `?` in the normal mode or in the Calendar Manager to open the Help. Use `j` / `k` or the
arrows to scroll, `PageUp` / `PageDown` to move a page, `Home` / `End` to jump, and `?`, `Esc`
or `q` to return. The Help lists every key. The popups show no key hints.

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

An overlay keeps its caller. `Esc` closes a child overlay and returns to its parent. The date
jump of the palette returns to the palette, and the editor of the Details returns to the same
Details with its scroll position. If the editor has changes, `Esc` asks first, and `Esc` in that
question returns to the editor.

## Calendar Manager

`gc` opens the Calendar Manager. It shows the visibility, the color, the source, the ID, the
permissions and the helper capabilities of each calendar. A form opens only when the calendar
and the helper allow the change.

| Key | Action |
| --- | --- |
| `c` (Calendar Manager) | Create calendar when supported by the backend |
| `e` (Calendar Manager) | Rename the selected calendar when permitted and supported |
| `C` (Calendar Manager) | Change the selected calendar color when permitted and supported |
| `d` (Calendar Manager) | Open destructive calendar deletion confirmation when permitted and supported |
| `Tab` / `Shift-Tab` | Next / previous Create Calendar field |
| `←` / `→` | Choose an explicit source by stable source ID |
| `Ctrl-S` | Submit Create Calendar |

## Mouse

No feature needs the mouse.
The wheel scrolls the Details and Help popups by one line, like `j` and `k`.
The Details scroll stops at the same limit as the keys. Other popups ignore the wheel.

A drag moves an event. In the Month grid and in the all-day lanes of the time grids, a drop
on another day moves the event by the days that the pointer moved, also when you grab a
multi-day event on a later day. A timed event keeps its start time and its duration.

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

`/` searches the cached events and loads nothing from EventKit while you type. The text matches
the title, the notes, the location, the attendees and the calendar title, without regard to
case. The filters are `/calendar:<id or title>`, `/location:Munich`, `/attendee:Ada`,
`/from:2026-09-01`, `/to:2026-09-30`, `/all-day:true|false` and `/recurring:true|false`. Quote
a value with spaces, for example `/attendee:"Ada Lovelace" planning`. `Enter` jumps to the
event. `Shift-Enter` opens its details.
