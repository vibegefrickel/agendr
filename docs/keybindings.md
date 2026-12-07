# Keyboard reference

## Navigation

agendr has one timeline and a zoom. A selected day is always set, and every key moves that day,
moves the selected event of that day, or changes the zoom. The levels are the Agenda of the
selected day and 3 to 11 day columns in steps of two. Then come the Fortnight, the Month, the
Year and the Years.

| Key | Action |
| --- | --- |
| `-` | Zoom out: Agenda, 3, 5, 7, 9 and 11 days, Fortnight, Month, Year, Years |
| `+` / `=` | Zoom in |
| `h` / `l`, `←` / `→` | Previous / next day. Year: the cell left / right on the screen, at the end of a row the next row. Years: the previous / next year |
| `j` / `k`, `↓` / `↑` | Agenda and day levels: previous / next event of the selected day. Fortnight and Month: one week back / forward. Year: the cell above / below in the same column. Years: ten years back / forward |
| `Tab` / `Shift-Tab` | Next / previous event of the selected day, not in the Year and the Years |
| `H` / `L` | Previous / next period of the zoom level: n days, a fortnight, a month, a year or ten years |
| `gt` / `t` | Today. After `g`, the status bar shows the keys that can follow |
| `gd` | Go to a date: the line `Go to date: ` in the omnibox |
| `PgUp` / `PgDn` | Scroll the time grid of the day levels and both grids of the Fortnight |
| `Enter` | Open the editor of the selected event. A recurring event asks for the scope first. The event of a read-only calendar opens in VIEW. Fortnight, Month and Year: show seven days from the selected day. Years: show the Year of the selected year |

The event order of `j` and `k` is the order of the screen: the all-day lanes from top to bottom,
then the timed events. In the Year, `h` and `l` follow the screen, also across a month border.
`l` on 31 December can go to a November cell in the same row. In the Years, the move stops at
1970 and at 2069.

If the terminal cannot show a level, that level is not reachable. `-` skips the levels that do
not fit. If no larger level fits, the status line says so. After a resize, agendr zooms in until
the level fits again.

The day levels start at the selected day. The Fortnight shows two stacked seven-day time grids
with a stable start. If the selected day leaves the two weeks, the grids move.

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
a `-`. The editor shows all other fields. The Month shows only the time and the title of
an event.

The selected event box has wide edges and the partner of its color. The partner is the bright
variant of a normal color, or the normal variant of a bright color. It takes the full width of its day and
covers the events under it. While a timed event is selected, the other boxes of its grid show
only their titles. A selected all-day event hides nothing. A click on the selected box reaches
the selected event. To reach an event under it, use `Tab` or `j` and `k`.

## Events

| Key | Action |
| --- | --- |
| `n` | Create an event in the editor |
| `a` | Open the insert line for the selected day (INSERT mode) |
| `e` | Edit the selected event |
| `x` | Delete the selected event |
| `D` | Duplicate the selected event into the editor, without the recurrence and the attendees |
| `u` | Undo the last event change |
| `Ctrl-R` | Redo the last undone event change |
| `Alt-h` / `Alt-l` | Move the selected event one day back / forward |
| `J` / `K` | Move the selected timed event later / earlier by the time step |
| `Alt-j` / `Alt-k` | Make the selected timed event longer / shorter by the time step |

The time step is `event.move_step_minutes` in the config. `Alt-j` and `Alt-k` need a timed event that
does not repeat. A key move or resize waits until the grid shows the last event change. A key in
that time does nothing. For a recurring event, `e`, `x`, `Alt-h`, `Alt-l`, `J` and `K` first
ask for the scope. `1` is this occurrence, `2` is this and all future occurrences, and `q` or
`Esc` cancels. agendr cannot change a whole series at once.

### Event editor

| Key | Action |
| --- | --- |
| `Tab` / `↓`, `Shift-Tab` / `↑` | Next / previous field |
| `←` / `→` | Previous / next choice of a choice field |
| `Space` | Toggle a toggle field or a weekday |
| `o` | Open the URL, else the location, in macOS. Not in a text field |
| `Ctrl-S` | Save |
| `Esc` | Cancel. If the editor has changes, a question asks first |

The Organizer and Attendees rows follow the URL. They are read-only, and the field move skips
them. A long attendee list ends with a row that counts the rest.

#### VIEW, the read-only editor

The event of a calendar without write permission opens in VIEW. The title is "Event", and the
status line names the calendar. The form shows every row, and the Notes and the Location wrap.

| Key | Action |
| --- | --- |
| `Tab` / `↓` / `j`, `Shift-Tab` / `↑` / `k` | Scroll one row |
| `PgUp` / `PgDn` | Scroll to the first or the last row |
| `o` | Open the URL, else the location, in macOS |
| `?` | Open the Help |
| `Esc` | Close |

When the Alerts field has the focus:

| Key | Action |
| --- | --- |
| `a` | Open the presets of a relative alarm, with Custom |
| `j` / `k`, `↓` / `↑` | Select an alarm or a preset |
| `Enter` | Select the preset, or edit the selected alarm |
| `x` | Delete the selected alarm |
| `Esc` | Cancel the preset or the custom edit. The alarms stay unchanged |

The editor changes relative alarms only. It shows absolute and provider-specific alarms as
protected and keeps them unchanged on save.

## Calendars and system

| Key | Action |
| --- | --- |
| `gc`, `m` | Open the Calendar Manager |
| `:` | Open the command line |
| `/` | Search the events |
| `r` | Refresh the events from EventKit |
| `R` | Retry the visible range after a failed load |
| `?` | Open the Help |
| `q` | Quit in the normal mode. In an overlay: close it |
| `Ctrl-C` | Quit. If the event editor or the Calendar Manager details pane has unsaved changes, ask to discard them first. If the Help is open above that form, close the Help first |
| `Esc` | Close the overlay |

## Command line

Press `:` to type a command in the omnibox. The commands are for rare, destructive or
parameterized actions. Every frequent action has a key.

| Command | Action |
| --- | --- |
| `:date` | Open the line `Go to date: `, the same as `gd` |
| `:date <date>` | Go to the date. The date takes the forms of the date line |
| `:delete` | Delete the selected event. The delete question asks first |
| `:delete!` | Delete the selected event without the delete question |
| `:help` | Open the Help at its end, where the commands stand |

| Key | Action |
| --- | --- |
| `Tab` | Complete the name as far as the matching names agree |
| `Enter` | Run the line. If the line runs nothing, the status line says why |
| `Esc` | Close the line |

The right edge of the line shows the names that start with the typed text. A recurring event
asks for the scope also after `:delete!`.

`gd` or `:date` opens the line `Go to date: ` in the omnibox, with the accepted forms at the
right edge. The line takes one date and nothing else (`tuilibr::time::Spoken`):

- `today`, `tomorrow`, `yesterday`, `heute`, `morgen`, `übermorgen` and `gestern`.
- A weekday in English or German. Today's weekday gives today, another weekday the next such day.
- `2026-11-29` and `29.11.2026`.
- `18.5.` without a year. A past date goes to the next year.
- English and German month names: `Mar 5` and `5. März`. A past date goes to the next year.

A date with a time or with other words is invalid. So is a year before 1970 or after 2069.

## In-app Help and the bottom bar

Press `?` in the normal mode or in the Calendar Manager to open the Help. Use `j` / `k` or the
arrows to scroll, and `PageUp` / `PageDown` to move a page. `Home` / `End` jump to the start or
the end. `?`, `Esc` or `q` return. The Help lists every key. Each popup shows its main keys as a
short hint at the bottom right of its box.

The bottom of the screen has two rows and no border, like vim. The first row is the status bar
of tuilibr, as in schnattr. It has a ground across the width. It shows, from left to right:

- the mode block: `NORMAL`, `INSERT`, `SEARCH`, `COMMAND`, `DATE`, `EDIT`, `VIEW`, `HELP` or
  `CALENDARS`, one letter below 80 columns,
- `NEXT: 14:00 Treffen mit Horst` for the first event within seven days,
- at the right the zoom level (`FORTNIGHT`), the date and the time,
- at the right edge the sync state, green, or a range or backend state, red on a failure.

If the bar is short, the zoom and the date go first. The next event gives way to the time and
the sync state.

The row under the bar is the omnibox. It shows the first of these items:

- a question with its answers,
- the typed line of the insert line, the date jump, the search or the command line, with the cursor,
- a notice in gray or an error in red.

If no item applies, the omnibox stays empty. On a narrow row, the text at the right edge of a
typed line gives way to the typed text.

An overlay keeps its caller. `Esc` closes a child overlay and returns to its parent. `Esc` in
the editor returns to the view with the
event selected. If the editor has changes, `Esc` asks first, and `Esc` in that question returns
to the editor.

## Questions

A question has no box. It shows in the omnibox under the bar, with its keys. The view above it
stays visible. `Enter` answers no question.

| Question | Keys |
| --- | --- |
| Discard the changes of the editor | `y` or `Y` saves. `n` or `N` discards. `Esc` returns to the editor |
| Delete an event | `y` deletes. `n`, `N`, `q` and `Esc` keep the event |
| The scope of a recurring event | `1` is this occurrence. `2` is this and all future occurrences. `q` and `Esc` cancel |
| Delete a calendar | `y` deletes. `n`, `q` and `Esc` keep the calendar |

## Calendar Manager

`gc` or `m` opens the Calendar Manager. It fills the screen above the status bar with two panes. The
list at the left shows the calendars by account. The details pane at the right shows the name,
the color, the source, the ID, the permissions and the helper capabilities of the selected
calendar. The pane with the focus has the colored box. The other pane is dim.

In the list:

| Key | Action |
| --- | --- |
| `j` / `k`, `↓` / `↑` | Select the previous / next calendar |
| `Space`, `Enter` | Show or hide the selected calendar |
| `Tab`, `Shift-Tab`, `l`, `i` | Move the focus to the details pane |
| `a` | If the helper can create calendars, create a calendar |
| `x` | If the calendar allows the change, delete the selected calendar after a confirmation |
| `?` | Open the Help |
| `Esc`, `q` | Return to the normal mode |

In the details pane:

| Key | Action |
| --- | --- |
| `↓` / `↑` | Next / previous row: Name, Color |
| `j` / `k` (Color row) | Next / previous row |
| text keys (Name row) | Edit the name with the keys of the text fields. `h`, `l`, `j`, `k` and `q` are text |
| `←` / `→`, `Space` (Color row) | Previous / next color: the color of the calendar and twelve theme colors |
| `Ctrl-S` | Save the changed rows |
| `Esc`, `Tab`, `Shift-Tab`, `h` (Color row) | Return to the list. A change asks to save first |
| `?` (Color row) | Open the Help |

If the calendar or the helper does not allow a change, the rows stay as they are, and the status
line names the reason.

In the create form:

| Key | Action |
| --- | --- |
| `Tab` / `↓`, `Shift-Tab` / `↑` | Next / previous field |
| `←` / `→` | Previous / next source of a new calendar |
| `Ctrl-S` | Save the form |
| `Esc` | Cancel the form |

## Mouse

No feature needs the mouse. A click selects the day or the event under the pointer. The Agenda
ignores clicks. The wheel
scrolls the time grid by one hour. In the Help and in VIEW, the wheel scrolls one line, like
`j` and `k`. Other popups ignore the wheel. In the Calendar Manager, a click on a calendar
selects it, and a second click shows or hides it. A click in the details pane moves the focus
there.

A drag moves an event. In the Month grid and in the all-day lanes of the time grids, a drop
on another day moves the event. The event moves by the days that the pointer moved. If you grab a multi-day event
on a later day, the same rule holds. A timed event keeps its start time and its duration.

## Text fields

Every text input uses these keys: the insert line, the date jump, the search, the command line, the
text rows of the event editor, the alarm text steps, the create form and the Name row of the
Calendar Manager. If a mode uses a
key for another purpose, the mode key wins.

| Key | Edit |
| --- | --- |
| A character without Ctrl, or Alt plus a letter other than B and F | Insert it at the cursor |
| `←` / `→` | Move one character |
| `Alt-←` / `Alt-→`, `Alt-B` / `Alt-F` | Move one word |
| `Home` / `End`, `Ctrl-A` / `Ctrl-E` | Move to the start / the end |
| `Backspace`, `Ctrl-H` | Delete the character before the cursor |
| `Delete`, `Ctrl-D` | Delete the character under the cursor |
| `Ctrl-W` | Delete the word before the cursor |
| `Ctrl-U` | Delete the whole text |
| `Ctrl-K` | Delete the text from the cursor to the end |
| `Ctrl-G` | Edit the text in `$VISUAL`, `$EDITOR` or `nvim`. A vim opens in insert mode with the cursor at the end |

Only the Notes field keeps its lines in the external editor. The editor joins the lines of
every other field with one space. A field has one row, and `⏎` shows a line break. The Notes
field of the event editor has three rows, wraps the text and scrolls to the cursor.

The mode keys that win:

- In the choice rows of the event editor, `←`, `→` and `Space` change the value.
- In the event editor, `Tab`, `↑` and `↓` move to another field.
- In the source row of the calendar create form, `←`, `→` and `Space` change the source.

## Insert line (INSERT mode)

`a` opens one input line for the selected day in the omnibox, after the prompt `+`. The
right edge names the day, for example `Wed 14 Jan`. The line has no popup. The line never holds
a date. The grammar is:

```
title  [time]  [im|in|bei|at|@ location]  [(notes)]  [im Kalender|in Kalender|in calendar name]
       [N Tage|N Wochen|für N Tage|N days|N weeks|for N days]  [repeat [N mal|N times|Nx]]
       [/ notes to the end]
```

| Key | Action |
| --- | --- |
| `Enter` | Open the full editor with the parsed values. If the line has a problem, the omnibox shows it |
| `Ctrl-S` | Save the event and its repeat on the selected day without the editor. If the line has a problem, nothing saves and the omnibox shows it |
| `Esc` | Cancel |

The text keys of the section "Text fields" work in the line, so `Ctrl-E` moves the cursor to the
end and `Ctrl-G` opens the line in the external editor.

The parts can come in any order. A phrase starts a part, and the part runs to the next phrase,
marker or parenthesis. The other words are the title. The keywords match whole words without
case, so `Internet` is text. The line never holds a date: `morgen` stays in the title.

Times: `um 9`, `at 9:30`, `9 Uhr`, `9:30`, `12-14`, `9:30–11`, `von 12 bis 14`, `from 12 to 14`,
`12:00 bis 14`, `12 Uhr bis 14 Uhr`. A clock shape is `9`, `09`, `9:30` or `09:30`. `von` and
`from` need an end, so `Geschenk von 3 Kollegen` stays text. Without `von`, `from`, `um` or `at`,
`bis` and `to` need a colon or `Uhr` at one end, or the start as the first word of the line. So
`12 bis 14 Meeting` is a time, and `Bring 2 to 3 bottles` stays text. A bare hour such as `9` is a
time only as the first word of the line or directly after a repeat at the start, so `Raum 3`
stays text. Before a clock shape, `at`
starts a time. Before another word, `at` starts a location. A line without a time creates an
all-day event. A start without an end uses `event.default_duration_minutes`. A range can end at
midnight: `22-24`, `22:00-24:00`, `22-0` or `10pm-12am`.

A time can also have `am` or `pm`: `1pm`, `1:30pm` or `at 1 pm`. `12am` is 00:00, and `12pm` is
12:00. A separate `pm` word counts anywhere: `Dinner at 7 pm (bring wine)` starts at 19:00. A
separate `am` word counts only when the time then ends the line, because German `am` means
"on the". So `Treffen um 10 am Bahnhof` keeps "am Bahnhof" in the title. A range needs `am` or
`pm` on both times: `9am-1pm`. `1-2pm` and `from 1 to 2 pm` are invalid.

`im`, `in`, `bei`, `at` and `@` start the location. As the last word of the line, `im`, `in`,
`bei` and `at` are text, so `Check in` is a title. `mit` and `with` end the location, and they go
to the title with the words after them. Words in parentheses are the notes. The notes end at the
closing parenthesis, and punctuation right after it is dropped. `/` starts notes that run to the
end of the line, so every word after `/` is text. `@` and `/` also work at the start of a word
(`@Cafe`). `im Kalender`, `in Kalender` and `in calendar` start the calendar name, and they win
over the location phrase. `Kalender kaufen` stays a title. A later phrase of a part that already
started stays text. The calendar name matches a part of a calendar title, and an exact title
wins. Without a calendar name, the event goes into the macOS default calendar. A timed event
gets the default alarm of the full editor.

Days: `3 Tage`, `für 3 Tage`, `3 days` and `for 3 days` create an all-day event from the
selected day over that number of days, from 1 to 366. `2 Wochen`, `für 2 Wochen`, `2 weeks` and
`for 2 weeks` count 7 days per week. `0 Tage`, `367 Tage` and `53 Wochen` stay text. With a time,
the days phrase stays text in the title, so `Workshop 3 Tage um 9` is a timed event with the
title `Workshop 3 Tage`.

Repeats: `täglich`, `jeden Tag`, `daily` and `every day` repeat daily. `wöchentlich`,
`jede Woche`, `weekly` and `every week` repeat weekly on the weekday of the selected day.
`monatlich`, `jeden Monat`, `monthly` and `every month` repeat monthly. `jährlich`, `jedes Jahr`,
`yearly` and `every year` repeat yearly. `alle 2 Tage`, `alle 2 Wochen`, `alle 2 Monate`,
`alle 2 Jahre` and `every 2 days` to `every 2 years` set an interval. `jeden zweiten Tag`,
`jede zweite Woche`, `jeden zweiten Monat`, `jedes zweite Jahr` and `every other day` to
`every other year` set the interval 2. `werktags`, `weekdays`, `on weekdays`, `Mo-Fr` and
`Mon-Fri` repeat weekly on Monday to Friday. `jeden Mo`, `jeden Montag`, `jeden Mo und Do`,
`jeden Mo, Mi und Fr`, `montags`, `every Mon`, `every Monday and Thursday` and `on Mondays`
repeat weekly on those days. A weekly interval takes weekdays after it: `alle 2 Wochen montags`,
`alle 2 Wochen am Mo und Do`, `every 2 weeks on Monday` and `every 3 weeks on Tue and Thu`.

The German weekdays are `Montag` to `Sonntag` and `Mo` to `So` with a capital first letter. The
English weekdays are `Monday` to `Sunday` and `Mon` to `Sun`. One phrase uses one language, so
`every so often` stays text. `jeden`, `jede`, `jedes` and `every` start a repeat only before a
weekday, a unit or a number with a unit, so `Party für jeden` stays a title. `alle` starts a
repeat only before a number, so `Alle Jahre wieder` stays a title. The German short names `Mo`
to `So` need a capital first letter, so `alle so müde` and `jeden do` stay text.

A repeat word without a lead (`daily`, `täglich`, `montags`, `werktags`, `Mo-Fr` and the others)
is a repeat only at the end of its part. The end of a part is the end of the line, a marker, a
parenthesis, `mit`, `with` or another phrase. So `Daily Standup um 9` is a title,
`Standup um 9 daily` repeats daily, and `Plan täglich mit Ada` repeats daily with the title
`Plan mit Ada`. In the calendar name, a repeat word without a lead is text
(`im Kalender Daily`). A repeat with a lead ends the name (`im Kalender Antje jeden Mo`).

If the selected day is not a listed weekday, the event starts on the next listed day. A repeat
works with a time and without one, and together with a days phrase. Directly after a repeat at
the start of the line, a bare hour is a time, so `täglich 9 Laufen` is daily at 9:00. Elsewhere,
a bare hour stays text.

An all-day event must not be longer than the period of its repeat, times the interval. The
period is 1 day for daily, 7 days for weekly, 28 days for monthly and 365 days for yearly. With
a weekday list, the limit is the smallest gap between two listed days: 3 days for
`jeden Mo und Do`, 1 day for `werktags`. A longer event, such as `Urlaub 3 Tage täglich`, is
invalid. Then `Ctrl-S` saves nothing and shows "An event of 3 days cannot repeat daily".
`Enter` opens the editor with both values. The same limit applies to a timed event in minutes,
for example when the default duration is longer than one day and the event repeats daily.

Counts: `5 mal`, `5 times` and `5x` directly after a repeat end the repeat after that number of
occurrences. Elsewhere they stay text, so `2x Kaffee` is a title.

## Search filters

`/` searches the cached events and loads nothing from EventKit while you type. The query shows
in the omnibox after `/`, with the count of the results at the right edge. The results show in a
box right above the bar. The text matches the title, the notes, the location, the attendees and
the calendar title, without regard to case. The filters are `/calendar:<id or title>`,
`/location:Munich`, `/attendee:Ada`, `/from:2026-09-01`, `/to:2026-09-30`, `/all-day:true|false`
and `/recurring:true|false`. Quote a value with spaces, for example
`/attendee:"Ada Lovelace" planning`. `Enter` jumps to the event.
