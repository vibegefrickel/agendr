# carl todo

This file lists the open work. Tick an item when it works. If an item fails, write the problem
under it.

## Known bugs

The lint rework of 2026-10-17 found these defects. The lint fixes kept the behavior, so each
item is still open unless it says otherwise.

### Application state (`src/app.rs`)

- [x] `refresh_calendar_metadata` always says "Calendar created, but …". Rename, color change
      and delete show the same text.
- [x] `synchronize` ignores the errors of `calendar_capabilities()` and `calendar_sources()`.
      The user sees no message.
- [x] When `cache.load_snapshot()` fails during a delete, carl drops the cache error. The user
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
      (`carl debug-events … | head`). Stop quietly with exit code 0 instead.
- [x] The cache recovery notice exists twice: once for stderr and once for the TUI.
- [x] The `eprintln!` of the cache recovery notice panics when stderr is a closed pipe.
- [x] The cache recovery notice says "has been quarantined" and "will be reloaded". Rewrite it
      in STE, and update `tests/cache_recovery.rs` with it.

### Diagnostics

- [x] `CARL_DEBUG`, `CARL_DEBUG_PIPELINE`, `CARL_DEBUG_IDENTITY` and `CARL_DEBUG_UI` write to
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

### Open decisions

- [ ] The cache recovery notice does not name the quarantine path. `CacheRecovery` knows the
      paths (`quarantined_paths`). Decide if the notice shows them.

## Tests

- [x] The PTY tests (`tests/pty_smoke.rs`) send keys after fixed delays. Under load, keys
      arrive before carl is ready, or Esc and the next key arrive together as Alt-key. Wait
      for the screen instead (read the `script` transcript, or a ready marker). Then remove
      the PTY override in `.config/nextest.toml`.
- [ ] Line coverage is 87.3% (2026-10-17, after the diagnostics change, `just coverage`). Add
      tests to the files with the lowest coverage first:

      | File | Lines |
      |---|---|
      | `src/backend/mod.rs` | 4.1% |
      | `src/cli/mod.rs` | 57.6% |
      | `src/terminal_input.rs` | 61.0% |
      | `src/cli/doctor.rs` | 71.0% |
      | `src/cli/debug_events.rs` | 75.2% |
      | `src/main.rs` | 85.1% |
      | `src/app.rs` | 85.2% |
      | `src/backend/eventkit.rs` | 87.2% |

## Follow-ups

- [ ] `App` has six independent `bool` flags (`#[expect(clippy::struct_excessive_bools)]`).
      Model the related ones as enums.
- [ ] Replace the hand-written argument parsing in `src/main.rs` and `src/cli/` with `clap`,
      as in schnattr.
- [ ] `src/app.rs` has about 11,500 lines and `src/ui.rs` about 5,000. Split them into
      modules, as pure code motion.
- [ ] The Swift helper has no lint. Add `swift format lint --strict` to `just check`.
- [ ] Before the first release: create `webgefrickel/carl` on Codeberg, clone
      `homebrew-tap` next to this repository, and run `just render` once more.
