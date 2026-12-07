# agendr

agendr is a keyboard-first calendar client for the macOS terminal. It uses the calendars that you
set up in macOS: iCloud, Google, Exchange, CalDAV, local, subscribed and birthday calendars. agendr
never sees your account passwords and has no sync of its own. Apple's EventKit does all the
calendar work.

The keys follow Neovim. The data comes from Apple Calendar. agendr has one timeline with a zoom
from one day to one hundred years. It has a command line, full event editing, recurring
events, alarms, search and an offline cache.

agendr is a fork of [apple-tui-calendar](https://github.com/dmshvedchenko/apple-tui-calendar)
(`tui-calendar`) by Dmitriy Shvedchenko and the Terminal Calendar contributors.

**Status:** agendr is in development and has no release yet. The maintainer tests it until the
end of 2026. The first release comes in Q1 2027 at the earliest.

## Install

You need macOS 13 or later, Rust (through rustup), just and the Xcode Command Line Tools (for the
Swift helper). The terminal must support true color and Unicode.

```sh
xcode-select --install
brew install rustup just
git clone https://github.com/vibegefrickel/agendr.git
git clone <the tuilibr repository> tuilibr
cd agendr
just install
```

agendr builds the shared terminal UI crate `tuilibr` as a path dependency. Its checkout must sit
next to the agendr checkout, as `../tuilibr`. tuilibr has no public repository yet.

`just install` builds a release binary and copies it to `~/.local/bin/agendr`, with its helper in
`~/.local/libexec/agendr/`. Set `PREFIX` to install into another prefix. `just uninstall` removes
both files again.

On the first start, macOS asks for access to your calendars. Select full access. If you deny the
access, agendr still shows the offline cache. You can allow the access later in System Settings >
Privacy & Security > Calendars. After a rebuild, macOS can ask again.

If something does not work, run `agendr doctor`. It shows the version, the paths, the cache, the
helper, the calendar permission and the number of calendars. It never shows event content.

## Features

- One timeline with a zoom (`+` and `-`). The levels are the Agenda of the selected day and
  3 to 11 day columns with a time grid, in steps of two. Then come the Fortnight, the Month with
  week numbers, the Year as a day selector and the Years from 1970 as a year selector. If the
  terminal cannot show a level, that level is not reachable.
- All-day events, overlapping events and a `NOW` line for the current time in the time grids.
  Event colors follow the terminal theme: each calendar gets its own theme color, near its color
  in macOS Calendar. Red and green come last, because red marks today and green marks the
  enabled calendars.
- Today shows in red in every level: a red header, a dark red shade and a `TODAY` block in the
  Agenda.
- The selected event box covers the full width of its day and shows its times, its location
  and its notes. While a timed event is selected, the other boxes show only their titles.
- An insert line (`a`): type `14:00 Treffen mit Horst @ Ort in Kalender privat / Pulli mitbringen`
  and press `Ctrl-S`. The event goes on the selected day. A line without a time is an all-day
  event.
- A command line (`:`) and a date jump.
- A vim-like status bar with the mode, the next event, the zoom level, the time and the sync
  state. A message line under it shows the typed query, the notices and the errors.
- Create, edit, duplicate and delete events, also single occurrences or all future occurrences
  of a recurring event.
- Recurrence rules and alarms as native EventKit data.
- A Calendar Manager (`m`): create, rename, recolor and delete calendars.
- Search over titles, notes, locations and participants, also offline.
- A demo mode with sample calendars: `agendr --mock`.

All keys are in [docs/keybindings.md](docs/keybindings.md).

### Limits

- EventKit gives invitees and RSVP status as read-only data. agendr shows them, but you must
  invite people and answer invitations in Calendar.app.
- When you edit or delete a recurring event, agendr asks: `1` for this occurrence, `2` for this
  and all future occurrences, `Esc` to cancel. It cannot change a whole series at once.
- Alarms that agendr cannot edit (absolute, custom or provider-specific alarms) show as
  **Custom / protected alarm**. agendr keeps them unchanged on save.
- Relative alarms of all-day events are read-only.

## Insert line

`a` opens one input line for the selected day:

```
title  [time]  [im|in|bei|at|@ location]  [(notes)]  [im Kalender|in Kalender|in calendar name]
       [N Tage|N days]  [repeat [N mal|N times]]  [/ notes to the end]
```

Examples: `14:00 Treffen mit Horst @ Ort in Kalender privat / Pulli mitbringen`,
`9-10:30 Standup in calendar work`, `Yoga um 18 jeden Mo und Do`, `Geburtstag Anna`. `Ctrl-S`
saves. `Enter` opens the full editor with the parsed values. The full grammar is in
[docs/keybindings.md](docs/keybindings.md).

## Event editor

Dates and times use local time in the format `YYYY-MM-DD HH:MM`.

To edit alarms, focus **Alerts**. `a` adds a preset or a custom duration (`5m`, `2h`, `1d`),
`j` / `k` select an alarm, `Enter` edits it and `x` removes it.

To edit the repeat, use the rows under **Repeat**. `←` and `→` choose `Never`, `Daily`,
`Weekly`, `Monthly` or `Yearly`. **Interval** sets the step, for example every 2 weeks. **Days**
holds the weekdays of a weekly repeat: `Space` toggles the day under the cursor. **Ends** chooses
`Never`, `On date` or `After occurrences`, and **End date** or **Occurrences** holds the limit. A
rule that the editor cannot show stays unchanged and shows as
**Custom / Unsupported recurrence**.

## Configuration

If `~/.config/agendr/config.toml` (or `$XDG_CONFIG_HOME/agendr/config.toml`) exists, agendr reads
that file. Otherwise it creates that file.
`agendr config path` shows the file in use. Older versions kept the config, the cache and the
log in `~/Library/Application Support/agendr`. At the first start, agendr moves these files to
the new folders. When a new folder already exists, agendr keeps it and leaves the old files.
These are the defaults:

```toml
week_start = "monday"          # "monday" or "sunday"
time_format = "24h"            # "24h" or "12h"
refresh_seconds = 60
backend = "eventkit"           # "eventkit" or "mock" (demo calendars)

[event]
default_duration_minutes = 60
default_start_time = "09:00"
time_rounding_minutes = 15
move_step_minutes = 15

[cache]
past_days = 365
future_days = 730

[timeline]
day_start = "08:00"            # the hours that the time grids fit on the screen
day_end = "21:00"
```

An unknown key or a wrong value stops agendr with an error that names the field.

agendr uses the ANSI colors of your terminal theme. Event colors come from the calendars. Two
background shades are fixed colors: `#1c1c1c` for the weekend and the dark red `#2c1715` for
today. The today shade needs a terminal with true color. A selected event box uses the partner
of its theme color: the bright variant of a normal color, or the normal variant of a bright
color.

These environment variables override paths, for tests and other install paths: `AGENDR_CONFIG`,
`AGENDR_DATA_DIR` and `AGENDR_SERVICE` (the path of the helper).

## Cache

agendr keeps an offline copy of your events in
`~/.cache/agendr/cache.sqlite3`. The cache holds no passwords or tokens, but
it holds your event data without encryption. If that matters to you, use FileVault.

You can delete the cache at any time. agendr loads the events again from EventKit. Only the
visibility choices of your calendars go away.

- `agendr cache info` shows facts about the cache.
- `agendr cache vacuum` makes the file smaller.
- `agendr cache prune` removes events outside the `[cache]` window.

If SQLite reports a corrupt cache, agendr moves the files aside as `*.corrupt.<timestamp>` and
starts with an empty cache. agendr never deletes these files. When everything works again, remove
them by hand.

## Logs

agendr writes warnings and errors to `~/.local/state/agendr/agendr.log`. At 10 MiB, the log
moves to `agendr.log.1`. `AGENDR_LOG` sets the level with
[`EnvFilter`](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html)
directives:

```sh
AGENDR_LOG=debug agendr                      # counts only, no event titles
AGENDR_LOG=trace agendr                      # also event titles
AGENDR_LOG=agendr::app=debug agendr          # only the cache refresh
```

The targets are `agendr::app`, `agendr::range::pipeline`, `agendr::range::identity`, `agendr::ui`
and `agendr::backend::eventkit`. CAUTION: Do not share `trace` logs. They contain event titles.

## How it works

```text
┌──────────────────────────────┐        JSON lines        ┌───────────────────────────┐
│ Rust / Tokio / Ratatui       │ ◀──────────────────────▶ │ Swift EventKit service    │
│ views, commands, background  │   requests + changes     │ permissions, CRUD, native │
│ worker, provider-neutral DTO │                          │ recurrence and alarms     │
└──────────────┬───────────────┘                          └─────────────┬─────────────┘
               │                                                       │
               ▼                                                       ▼
       SQLite WAL cache                                     macOS Calendar database
       + preferences                                        + configured accounts
```

The Rust binary draws the views and keeps the cache. A Swift helper, `agendr-service`, is the
only part that talks to EventKit. The binary starts the helper and talks to it over stdin and
stdout. It opens no network socket. [docs/ipc.md](docs/ipc.md) describes the protocol and how to
recover from helper errors.

## Development

```sh
brew install cargo-nextest cargo-deny cargo-llvm-cov
just              # format check, clippy, swift-lint, tests, rustdoc and cargo deny
just run --mock   # build and start with demo calendars
just --list       # all recipes
```

The tests never touch your real calendars or your real cache. If you have more than one Xcode SDK,
select one with `xcode-select`, or pass it to the build:

```sh
SWIFT_BUILD_FLAGS="--disable-sandbox --sdk $(xcrun --sdk macosx --show-sdk-path)" just build
```

`AGENTS.md` has the code layout, the rules and the workflow for contributors. The git history holds
the releases of upstream `tui-calendar` before the fork.

## AI assistance

The maintainer writes agendr with the help of Claude by Anthropic, mainly the models Claude Opus
and Claude Fable. The maintainer reviews and tests each change.

## License

MIT. See `LICENSE`. agendr is a fork of
[apple-tui-calendar](https://github.com/dmshvedchenko/apple-tui-calendar) by Dmitriy Shvedchenko
and the Terminal Calendar contributors. Upstream is MIT too.
