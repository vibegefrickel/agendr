# Agendr

Agendr is a fork of [apple-tui-calendar](https://github.com/dmshvedchenko/apple-tui-calendar) (`tui-calendar`) by Dmitriy Shvedchenko and the Terminal Calendar contributors, published under the MIT license.

Agendr is a keyboard-first macOS calendar client built with Rust, Ratatui, Swift, and Apple's EventKit framework. It discovers the same iCloud, Google, Exchange, CalDAV, local, subscribed, and birthday calendars already configured in macOS—without handling account credentials or implementing a second synchronization stack.

The interaction model is deliberately close to “Neovim + Apple Calendar”: day, week, month, and agenda views; Vim-style commands; full event editing; native recurrence rules and alarms; calendar filters; global search; and a persistent offline cache.

## What works

- Day timeline with current-time marker, overlapping events, and calendar colors
- Shared day/week time grid with all-day lanes, vertical scrolling, overlap columns, selected-event contrast, and current-time marker
- Seven-column week view, a selectable month grid with ISO week numbers, and a date-grouped agenda with Today/Tomorrow labels
- Optional account-grouped calendar sidebar, context-aware searchable command palette (`:`), and fast date jump
- Read-only Calendar Manager (`gc`) with source, permissions, capability, color, and visibility details
- Capability-aware Calendar Manager create, rename, color, and cancel-by-default delete workflows with typed errors and metadata-only refreshes
- Offline deterministic Quick Add (`a`) with a live preview, explicit `Ctrl-S` save, `#Calendar` / `@Location` tokens, English/German date words, and structured-editor fallback
- Calendar discovery with account, provider, color, permission, and writable state
- Create, inspect, edit, and delete events, including one/future recurring occurrence scope
- Native `EKRecurrenceRule` daily, weekly, monthly, yearly, interval, ordinal-weekday, count, and end-date representation
- Structured multiple basic relative reminders, with native/provider-specific alarms preserved read-only
- Title, calendar, dates, all-day, location, notes, URL, timezone, availability, organizer, and participant display
- Offline-first global search over cached title, notes, location, and participants, with stable-calendar, date, all-day, and recurrence filters
- Debounced EventKit change notifications plus periodic background refresh over a daily-use cache window; rendering never waits for EventKit or SQLite
- SQLite WAL cache with atomic refreshes, schema migrations, fast startup, and offline browsing; no passwords, tokens, or calendar credentials
- First-run permission handling and clear denied/revoked states
- Mock backend via `--mock` for development and CI

### EventKit invitation limitation

Apple's public EventKit API exposes event organizers, attendees, and participant responses as read-only. It provides no public API for adding invitees or changing the current user's RSVP. Agendr clearly displays this read-only participant information and never presents attendee-editing or RSVP controls. Those actions must be completed in Calendar.app. All other supported event fields are saved through EventKit.

## Requirements

- macOS 13 or newer (macOS 14+ uses the full-access Calendar permission API)
- A current Rust toolchain
- Xcode Command Line Tools or Xcode with Swift Package Manager
- A true-color, Unicode-capable terminal

## Build and run

agendr uses [just](https://github.com/casey/just) as its task runner. `just --list` shows
all recipes, and `AGENTS.md` describes them.

```sh
just build
./target/release/agendr
```

Installed builds keep the Rust binary in `bin/` and the native helper in `libexec/agendr/`. The binary resolves that runtime-relative helper automatically, so Homebrew installations do not depend on the source tree or the current working directory. `service_path` and `AGENDR_SERVICE` remain explicit overrides for development and diagnostics.

If helper discovery fails, `agendr doctor` and the startup error print the
first exact path searched. Resolution order is `service_path`,
`AGENDR_SERVICE`, the installed sibling `libexec` helper, the adjacent
`target/release/agendr-service` staged by `just build`, then the two
repository development build locations.

### Opt-in diagnostics

agendr writes diagnostics to `agendr.log` in the data directory
(`~/Library/Application Support/agendr/` or `AGENDR_DATA_DIR`). At 10 MB, the log moves to
`agendr.log.1`, and agendr starts a new file. Only the owner can read the files. The TUI never
writes diagnostics to the terminal. When the commands `doctor`, `cache` and `debug-events` run
in a terminal, they also write the log lines to stderr. If the log file does not open, agendr
starts without it and shows the reason.

Without `AGENDR_LOG`, agendr logs warnings and errors only. `AGENDR_LOG` takes
[`EnvFilter`](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html)
directives:

```sh
AGENDR_LOG=debug just run --mock               # all counts, no event titles
AGENDR_LOG=trace agendr                          # also the lines with event titles
AGENDR_LOG=agendr::range=trace agendr              # the fetch-to-cache pipeline and the identity audit
AGENDR_LOG=agendr::range::identity=debug agendr    # the occurrence identity counts only
AGENDR_LOG=agendr::app=debug agendr                # the cache refresh lifecycle
AGENDR_LOG=agendr::ui=trace agendr                 # the agenda row construction
AGENDR_LOG='agendr::range[pipeline{date=2026-10-17}]=trace' agendr   # the pipeline events of one day
```

The `date` field is the UTC start date of the event. The targets are `agendr::app`,
`agendr::range::pipeline`, `agendr::range::identity`, `agendr::ui` and `agendr::backend::eventkit`
(the helper start). Lines at `trace` can contain event titles and identifiers. Use them only in
a private support session, and remove them from shared logs.

To explore the UI without touching Calendar data:

```sh
just run --mock
```

Run the full gate (formatting, clippy with every warning as an error, tests, rustdoc,
dependency policy) and the line coverage with:

```sh
just check
just coverage
```

The suite includes child-process recovery coverage and macOS PTY smoke tests.
Those tests use disposable JSON-lines helpers injected through a temporary
`service_path`; they never modify or exercise failure behavior in the native
EventKit helper.

Check a local installation without opening the TUI:

```sh
agendr doctor
```

It reports the binary version, macOS and architecture, config/database paths, SQLite integrity/schema version, EventKit availability, authorization state, calendar count, and IPC protocol version. It never prints event content.

If multiple Xcode/Command Line Tools SDKs are installed, select the matching toolchain with `xcode-select`. `SWIFT_BUILD_FLAGS` can pass an explicit SDK to `just` when diagnosing a mismatched local toolchain. Keep `--disable-sandbox` in the value:

```sh
SWIFT_BUILD_FLAGS="--disable-sandbox --sdk $(xcrun --sdk macosx --show-sdk-path)" just build
```

## Calendar permission

On first launch, the native service displays the macOS Calendar permission prompt with this explanation:

> Agendr requires access to macOS calendars.

Choose full access. If permission is denied or later revoked, the application remains usable for offline browsing and shows the corrective System Settings path:

`System Settings → Privacy & Security → Calendars`

The usage description is embedded directly in the Swift command-line executable. Moving or rebuilding an unsigned development binary can cause macOS to ask again because TCC identifies the executable by its code identity.

## Configuration and data

The configuration file is `~/.config/agendr/config.toml` (or `$XDG_CONFIG_HOME/agendr/config.toml`) when that file exists; otherwise the platform configuration directory is used and a default file is created there (`~/Library/Application Support/agendr/config.toml` on macOS). `agendr config path` prints the active location.

```toml
week_start = "monday"
time_format = "24h"
default_view = "week"
refresh_seconds = 60
backend = "eventkit"

[event]
default_duration_minutes = 60
default_start_time = "09:00"
time_rounding_minutes = 15
move_step_minutes = 15

[cache]
past_days = 365
future_days = 730

[timeline]
day_start = "08:00"
day_end = "21:00"
```

`[timeline]` sets the hours that the Day and Week views fit onto the screen, like
"Day starts at" and "Day ends at" in Calendar.app. The row height adapts between
10 and 60 minutes per row, so the window fills the grid. If the rows up to
midnight leave spare rows, the grid starts earlier. The rest of the day scrolls
with PgUp and PgDn.

Set `backend = "mock"` for permanent demo mode. `service_path` can point to a non-adjacent native service. `AGENDR_CONFIG`, `AGENDR_SERVICE`, and `AGENDR_DATA_DIR` are useful overrides for packaging and test isolation.

Configuration is validated strictly before startup: unknown keys and invalid
values report their exact field instead of silently falling back. Supported
values are `monday` / `sunday` for `week_start`,
`12h` / `24h` for `time_format`, `day` / `week` / `month` / `agenda` for
`default_view`, and `eventkit` / `mock` for `backend`.

agendr uses the ANSI colors of the terminal: the terminal foreground and background,
blue for the focus, green for success, red for errors and the dim color for
secondary text. The terminal theme sets the look. Calendar colours come from the
calendars themselves.

New events use the selected event time when one is active; otherwise they use the configured day default or a rounded current time. `D` duplicates an event into the editor while deliberately dropping recurrence and attendee state. Fast move/resize shortcuts are limited to non-recurring writable events, so a series is never changed silently.

The editor keeps existing native alarms intact when an unrelated field is saved. Basic relative alarms have a structured multi-reminder manager; custom, absolute, or provider-specific alarms are shown as **Custom / protected alarm** and are preserved read-only. Duplicating an event with protected alarms is blocked so those alarms are never silently discarded.

For all-day events, relative reminders are preserved but cannot be edited or created: EventKit represents their anchor as a floating date, so the current elapsed-seconds model cannot truthfully describe calendar-relative reminders. All-day absolute alarms are editable only when EventKit supplied an explicit event timezone; fallback or old-cache timezone context remains protected. Quick Add rejects `all-day` combined with `/alert:`.

All-day events fetched from current helpers also carry trusted, provider-normalized
calendar-date metadata. Read-side calendar membership uses that date-only range
when available; older cached events retain a compatibility fallback. Event
editing updates retain their explicit compatibility boundary, while structured
creation, Quick Add, and trusted all-day duplicates create events from
date-only ranges. A legacy all-day event without trusted date metadata cannot
be duplicated safely and prompts for a refresh instead of guessing from UTC.

Editing or deleting a recurring event first asks for an explicit scope: `1` for
this occurrence, `2` for this and future events, or `Esc` to cancel. Entire
series actions are not currently exposed.

Event selection is keyed by the provider's stable event ID, never by title or
time matching. After an authoritative refresh, a returned mutation identity is
preferred when it exists; otherwise the normal deterministic visible-list
fallback is used. A removed event closes its details view rather than showing
stale details for a fallback row.

The SQLite cache lives under the platform application-data directory (normally `~/Library/Application Support/agendr/cache.sqlite3`). Calendar visibility preferences are retained across metadata refreshes. Deleting the cache only removes offline data and local visibility choices; EventKit calendars and events are unaffected.

### Cache recovery

At startup, the cache is migrated and checked for SQLite integrity. If SQLite
reports corruption, Agendr never deletes it: it moves
`cache.sqlite3` and any `cache.sqlite3-wal` / `cache.sqlite3-shm` companions
aside in the same directory as uniquely named `*.corrupt.<timestamp>` files,
then creates an empty cache. The app reports that calendar data will be
reloaded from EventKit. These quarantined files contain only local offline
data; inspect or remove them manually after confirming recovery. Filesystem
permission failures are not treated as corruption and remain explicit errors.
A cache written by a newer schema version is also left untouched rather than
quarantined; update Agendr before opening it.

Use `agendr cache info` to inspect its non-private metadata, `agendr cache vacuum` to compact it, and `agendr cache prune` to transactionally remove events outside the configured retention window.

Successful EventKit fetches are tracked as half-open UTC intervals (`[start, end)`) independently of the number of returned events. This prevents empty, already-fetched periods from being requested repeatedly; overlapping or adjacent fetch coverage is compacted automatically.

Post-mutation reconciliation remains narrow for ordinary and **This
occurrence** changes. **This and future events** changes instead
authoritatively refresh the already-loaded cache coverage beginning at the
affected occurrence. EventKit remains the source of truth because it may split
a series and assign replacement occurrence IDs; unloaded cache gaps are never
filled merely because a future-series mutation occurred.

## Event editor syntax

Date/time fields use local time in `YYYY-MM-DD HH:MM` format.

Alerts use a structured manager for basic relative reminders. Focus **Alerts**, then use `a` to add a preset or custom `5m` / `2h` / `1d` duration, `j`/`k` to select an entry, `Enter` to edit it, and `d` to remove it. Existing absolute and custom provider alarms remain protected rather than being converted or rewritten.

Recurrence is mapped to native EventKit rules:

- `none`
- `daily:1`
- `weekly:1:MO,WE,FR`
- `weekly:2:TU`
- `monthly:1:2TU` (second Tuesday)
- `yearly:1`

See [the complete keyboard reference](docs/keybindings.md).

## Architecture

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

The UI never imports or links EventKit. One long-lived `EKEventStore` lives in the Swift process, and request IDs allow the Rust client to correlate asynchronous responses. The newline-delimited protocol is explicitly versioned (currently v2); mismatched helper binaries fail clearly. `EKEventStoreChanged` notifications trigger atomic cache refreshes. See [the IPC protocol](docs/ipc.md).

## Install

Install the binary and the native EventKit helper into a prefix:

```sh
just install                    # into ~/.local
PREFIX=/usr/local just install  # into another prefix
```

The target installs `agendr` in `bin/` and the native EventKit helper in
`libexec/agendr/`. `agendr doctor` reports the resolved helper path. If
installation or launch fails, first run:

```sh
agendr doctor --mock
```

Then review [Calendar permission](#calendar-permission),
[Cache recovery](#cache-recovery), and [IPC troubleshooting](docs/ipc.md#ipc-troubleshooting-and-recovery).
The bundled helper is native EventKit code and is installed beside the binary;
no source-tree helper path is required. `just uninstall` with the same
`PREFIX` removes both files.

agendr has no published release yet. The maintainer tests agendr until the end of
2026. The first release comes in Q1 2027 at the earliest. Until then, build agendr
from source. Releases will be universal macOS archives on
[Codeberg](https://codeberg.org/webgefrickel/agendr), with a Homebrew formula in
`webgefrickel/homebrew-tap` and an `install.sh` (templates in [packaging/](packaging)).
The upstream Homebrew tap installs the original `tui-calendar`, not `agendr`.

## Security and privacy

- Calendar access stays inside the native EventKit service.
- The application never reads or stores account passwords, OAuth tokens, or calendar credentials.
- The IPC service accepts only local stdin and emits only local stdout; it opens no socket.
- Cached event content is stored unencrypted with the user's normal filesystem permissions. Protect the macOS account and disk with FileVault when calendar contents are sensitive.

## License

MIT
