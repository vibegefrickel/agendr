# The input rewrite

This brief is the plan of the rewrite of the overlays, the input fields and the modes. It holds
the scope and the order of the first part: the text input, the insert line and the Details
popup. The maintainer decided the open points on 19 November 2026. `docs/todo.md` tracks the
steps. Later parts of the rewrite extend this file.

## Goals

- One text field type for every text input. It has a cursor, readline keys and `Ctrl-G` for the
  external editor.
- The insert line is one input without a preview. It parses German and English phrases.
  `Enter` opens the full editor with the parsed values. `Ctrl-S` saves without the editor.
- A new event goes into the macOS default calendar. agendr reads it from EventKit and has no
  config key for it.
- The Details popup goes away. `Enter` on an event opens the editor.

## Decisions

- **The line never holds a date.** The event goes on the selected day. The parser has no words
  such as "morgen" or "tomorrow". Such a word stays in the title.
- **Default calendar:** the helper sends `defaultCalendarForNewEvents` with the calendar list.
  This is a protocol change to v3. If the default calendar is read-only or missing, the first
  writable calendar wins, as today.
- **Phrases:** German and English. The complete grammar is in the next section.
- **Details:** removed. A read-only event opens the editor in a read-only state. The fields
  that the editor cannot edit show as read-only rows: Organizer, Attendees and URL. `o` in the
  editor opens the URL or the location, as it did in the Details.
- **Save:** `Enter` in the line opens the editor. `Ctrl-S` saves from the line. If the line is
  not ready, the status line shows the first problem, as today.
- **No new config key.** The editor command comes from `$VISUAL`, then `$EDITOR`, then `nvim`.

## The text field

One type, `TextField`, in `src/text_field.rs`. It holds the text and the cursor as a character
index, never a byte index. It has no dependency on ratatui or crossterm. The App maps a key to a
`TextField` edit. The UI draws the text and the cursor from it.

| Key | Edit |
| --- | --- |
| a character | Insert at the cursor |
| `←` / `→` | Move the cursor one character |
| `Alt-←` / `Alt-→`, `Alt-B` / `Alt-F` | Move the cursor one word |
| `Home` / `End`, `Ctrl-A` / `Ctrl-E` | Move the cursor to the start or the end |
| `Backspace`, `Ctrl-H` | Delete the character before the cursor |
| `Delete`, `Ctrl-D` | Delete the character under the cursor |
| `Ctrl-W` | Delete the word before the cursor |
| `Ctrl-U` | Delete from the start to the cursor |
| `Ctrl-K` | Delete from the cursor to the end |
| `Ctrl-G` | Open the text in the external editor |

Every text input uses the type: the insert line, the text fields of the event editor, the
alarm text, the search, the palette, the date jump and the calendar forms. The current inputs
can only add a character at the end and delete with `Backspace`.

`Ctrl-E` in the insert line opens the full editor today. `Enter` takes that role, so `Ctrl-E`
is free for the cursor.

### The external editor

`Ctrl-G` writes the text to a temporary file with mode 0600, leaves the TUI and starts the
editor on that file. When the editor ends, agendr reads the file, erases it and enters the TUI
again. The text of the field is the file content. A one-line field joins the lines with one
space. The Notes field keeps the lines.

The steps that leave and enter the TUI live in `TerminalSession` (`src/terminal_session.rs`):
leave the alternate screen, end the raw mode and the mouse capture, then the reverse. The
crossterm `EventStream` of the event loop must not read while the editor runs. The worker
thread runs on, and its updates wait in the channel.

If the editor exits with an error, the text of the field stays as it was, and the status line
shows the error. If no editor command exists, the status line says so.

## The insert line grammar

The parser (`src/insert_line/`) reads one line. The words of the line go into the title, the
time, the location, the notes and the calendar. The phrases below start a part. A part runs to
the next phrase or to the end of the line. The symbol markers `@` (location) and `/` (notes)
stay. A phrase can stand anywhere in the line, not only at the start.

| Part | German | English | Symbol |
| --- | --- | --- | --- |
| time | `von 12 bis 14`, `12 bis 14`, `um 12`, `12 Uhr`, `12:30 Uhr` | `from 12 to 14`, `12 to 14`, `at 12`, `at 12:30` | `12-14`, `12:30`, `9–10:30` |
| location | `im X`, `in X`, `bei X` | `at X`, `in X` | `@ X` |
| notes | `(X)` | `(X)` | `/ X` |
| calendar | `im Kalender X`, `in Kalender X` | `in calendar X` | — |

Rules:

- A time has 24-hour clock shapes: `9`, `09`, `9:30`, `09:30`. A time phrase takes one or two
  such shapes. `at` or `um` before a clock shape is a time, not a location. Without a time, the
  event is all-day. A start without an end uses `event.default_duration_minutes`.
- `von X bis Y` and `from X to Y` need both ends. `von 3` alone is title text. `X bis Y` and
  `X to Y` without `von` or `from` are a time only when both shapes have a colon or `Uhr`.
  `Bring 2 to 3 bottles` is a title. A bare hour such as `9` is a time only as the first word.
- The bare words `Kalender X` and `calendar X` do not start the calendar. `Kalender kaufen` is a
  title. (Decision of 19 November 2026 after the pre-review.)
- `/` notes run to the end of the line. A phrase inside them is text. `(...)` notes end at the
  closing parenthesis, also when punctuation follows it.
- The calendar phrase wins over the location phrase: `im Kalender Antje` is the calendar
  "Antje", not the location "Kalender Antje". The calendar name matches a part of a calendar
  title, and an exact title wins, as today.
- The location phrase takes the words up to the next phrase, marker or parenthesis. The words
  `mit` and `with` end a location and go to the title.
- Words in parentheses are the notes. `/` also starts the notes.
- The first phrase of a part wins. A second phrase of the same part stays text in the current
  part.
- The keywords match without case. A keyword inside a word is text: `Internet` does not start a
  location.
- The parser never fails on free text. If no phrase matches, the whole line is the title. The
  user fixes the fields in the editor.

Examples, all on the selected day:

| Line | Time | Title | Location | Notes | Calendar |
| --- | --- | --- | --- | --- | --- |
| `von 12 bis 14 mit Heino Mittagessen im Sonstworestaurant (bring Bargeld mit)` | 12:00–14:00 | mit Heino Mittagessen | Sonstworestaurant | bring Bargeld mit | default |
| `Zahnarzt um 9 im Kalender Antje` | 9:00–10:00 | Zahnarzt | — | — | Antje |
| `Lunch with Ada at 12:30 at Cafe Nord` | 12:30–13:30 | Lunch with Ada | Cafe Nord | — | default |
| `Urlaub` | all-day | Urlaub | — | — | default |
| `14-16 Stand-up @ Room 3 / Bring the slides` | 14:00–16:00 | Stand-up | Room 3 | Bring the slides | default |
| `morgen Frühstück in calendar Work` | all-day | morgen Frühstück | — | — | Work |

## The default calendar

- The helper sends `"isDefault": true` on the calendar of `defaultCalendarForNewEvents` in the
  calendar list. Every other calendar has `"isDefault": false`. `IPC_PROTOCOL_VERSION` goes to
  3 in Rust and in Swift. `docs/ipc.md` gets the field.
- `CalendarInfo` gets `is_default: bool`. The cache stores it in the `calendars` table. This is
  schema v4 with a migration step that adds the column with the default 0.
- `MockBackend` marks one demo calendar as the default.
- Every create path reads `App::default_calendar()`: the insert line, `n` in the editor and the
  palette. The function returns the default calendar if it is writable, else the first writable
  calendar, else `None`.
- The Calendar Manager shows the default calendar with a marker.

## The removal of the Details

- `Enter` on an event opens the editor. For a recurring event, the scope question comes first,
  as with `e`.
- A read-only event opens the editor in a read-only state. The editor shows every field, and
  no key changes a value. `Ctrl-S` does nothing. The status line says that the calendar is
  read-only.
- The editor gets read-only rows for Organizer, Attendees and URL, after the Notes.
- `o` in the editor opens the URL, else the location, in macOS. This was `o` in the Details.
- The search result opens on `Enter` in the Agenda, as today. `Shift-Enter` goes away.
- The palette actions that read "the event of the open Details" read the selected event.
- `Modal::Details`, `Mode::Details`, `src/ui/modals/details.rs`, the `DETAILS` mode block, the
  Details tests and the Details snapshots go away. `docs/keybindings.md` and the Help lose the
  Details section.

## Order

Each step is one worker or one commit. Each step passes `just check` alone.

1. **The parser.** The grammar above, in `src/insert_line/`. The output type
   `InsertLineParseResult` stays, so the App needs no change. Tests for every example and
   every rule. Independent.
2. **The default calendar.** The helper, the protocol v3, `CalendarInfo`, the cache schema v4,
   the mock, `App::default_calendar()` and the Calendar Manager marker. Independent.
3. **`TextField` and the external editor.** The type with its tests, and the leave-and-enter
   steps of `TerminalSession` with the editor call. No input uses them yet. Independent.
4. **The text field in every input.** Each input holds a `TextField`. The key handlers map
   the keys of the table. The UI draws the cursor. `Ctrl-G` works in every field. After 3.
   Two duties from the pre-review of step 3: drop the crossterm `EventStream` before `suspend`
   and make a new one after `resume`, because a pending poll takes keys from the editor. Ignore
   SIGINT and SIGQUIT while the editor runs, because raw mode is off and `Ctrl-C` kills agendr.
5. **The insert line.** The popup loses the preview. `Enter` opens the editor with the parsed
   values. `Ctrl-S` saves. After 1, 2 and 4.
6. **The removal of the Details.** The read-only editor, the read-only rows, `o`, `Enter`, the
   palette and the search. The removal of the Details code, tests and snapshots. After 4.

Steps 1, 2 and 3 run in parallel. Steps 4, 5 and 6 touch `src/app/keys.rs`, `src/app/modal.rs`
and `src/ui/mod.rs`, so they run one after the other.

## Out of scope

- Date words in the line. The selected day is the date.
- 12-hour clock shapes such as `2pm`.
- A config key for the default calendar or the editor command.
- Other popups and forms. They keep their layout. Only their text inputs change.
