//! The command-line arguments. The doc comments are the help text of clap.

#![expect(
    clippy::doc_markdown,
    reason = "clap shows the doc comments as help text, and backticks show in the terminal"
)]

use clap::{Args, Parser, Subcommand};
use jiff::civil::Date;

/// A keyboard-first macOS Calendar client for the terminal
#[derive(Debug, Parser)]
#[command(
    name = "agendr",
    version,
    disable_help_subcommand = true,
    after_help = "Without a command, agendr opens the calendar."
)]
pub(crate) struct Cli {
    /// Use demo calendars instead of EventKit
    #[arg(long)]
    pub(crate) mock: bool,
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

/// The subcommands. Without a subcommand, agendr opens the calendar.
#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Check the configuration, the cache and the EventKit connection
    Doctor {
        /// Use demo calendars instead of EventKit
        #[arg(long)]
        mock: bool,
    },
    /// Show the event pipeline for one local calendar day
    DebugEvents(DebugEventsArgs),
    /// Show or clean the local cache
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
    /// Show facts about the configuration
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

/// The options of `agendr debug-events`.
#[derive(Debug, Args)]
pub(crate) struct DebugEventsArgs {
    /// The local calendar day to examine
    #[arg(value_name = "YYYY-MM-DD", value_parser = parse_date)]
    pub(crate) date: Date,
    /// Load the EventKit range again and save it in the cache
    #[arg(long)]
    pub(crate) refresh: bool,
    /// Start the EventKit range on this day (default: the examined day)
    #[arg(long, value_name = "YYYY-MM-DD", value_parser = parse_date)]
    pub(crate) range_start: Option<Date>,
    /// End the EventKit range before this day (default: the next day)
    #[arg(long, value_name = "YYYY-MM-DD", value_parser = parse_date)]
    pub(crate) range_end: Option<Date>,
    /// Use demo calendars instead of EventKit
    #[arg(long)]
    pub(crate) mock: bool,
}

/// The actions of `agendr cache`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub(crate) enum CacheAction {
    /// Show the path, the size and the contents of the cache
    Info,
    /// Make the cache file smaller with the SQLite VACUUM command
    Vacuum,
    /// Remove the cached events outside the retention window
    Prune,
}

/// The actions of `agendr config`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub(crate) enum ConfigAction {
    /// Show the path of the active configuration file
    Path,
}

impl Cli {
    /// Tells if agendr uses the demo calendars: `--mock` before or after the subcommand.
    pub(crate) const fn use_mock(&self) -> bool {
        self.mock
            || match &self.command {
                Some(
                    Command::Doctor { mock } | Command::DebugEvents(DebugEventsArgs { mock, .. }),
                ) => *mock,
                _ => false,
            }
    }

    /// Tells if the subcommand logs to a terminal stderr. The TUI owns the screen, and
    /// `config path` writes no log.
    pub(crate) const fn is_logging_command(&self) -> bool {
        matches!(
            self.command,
            Some(Command::Doctor { .. } | Command::DebugEvents(_) | Command::Cache { .. })
        )
    }
}

/// Lets clap give a date error that names the argument, as `--range-start` or `<YYYY-MM-DD>`.
fn parse_date(value: &str) -> Result<Date, String> {
    // The old parser took a space after the date. `strptime` takes one only before it.
    Date::strptime("%Y-%m-%d", value.trim_end())
        .map_err(|error| format!("the date must use YYYY-MM-DD ({error})"))
}

#[cfg(test)]
mod tests {
    use super::{CacheAction, Cli, Command, ConfigAction, DebugEventsArgs, parse_date};
    use clap::{CommandFactory as _, Parser as _, error::ErrorKind};
    use jiff::civil::date;

    /// Parses the arguments after the program name.
    fn parse(arguments: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("agendr").chain(arguments.iter().copied()))
    }

    #[test]
    fn a_date_argument_takes_the_forms_of_the_old_parser() {
        // The old parser took these texts. Each one gives the same date.
        for text in ["2026-11-19", " 2026-11-19", "2026-11-19 ", "+2026-11-19"] {
            assert_eq!(parse_date(text), Ok(date(2026, 11, 19)), "{text:?}");
        }
        assert_eq!(parse_date("2026-1-9"), Ok(date(2026, 1, 9)));
        // The old parser refused these texts. `jiff` reads some of them as a date.
        for text in [
            "20261119",
            "2026-11-19T10:00",
            "2026/11/19",
            "2026-02-30",
            "",
        ] {
            assert!(parse_date(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn the_argument_definitions_are_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn without_arguments_agendr_starts_the_tui_with_eventkit() {
        let arguments = parse(&[]).unwrap();
        assert!(arguments.command.is_none());
        assert!(!arguments.use_mock());
        assert!(!arguments.is_logging_command());
    }

    #[test]
    fn mock_starts_the_tui_with_demo_calendars() {
        let arguments = parse(&["--mock"]).unwrap();
        assert!(arguments.command.is_none());
        assert!(arguments.use_mock());
    }

    #[test]
    fn doctor_takes_mock_before_or_after_the_command() {
        let arguments = parse(&["doctor"]).unwrap();
        assert!(matches!(
            arguments.command,
            Some(Command::Doctor { mock: false })
        ));
        assert!(!arguments.use_mock());
        assert!(arguments.is_logging_command());
        assert!(parse(&["doctor", "--mock"]).unwrap().use_mock());
        assert!(parse(&["--mock", "doctor"]).unwrap().use_mock());
    }

    #[test]
    fn debug_events_takes_a_date_and_uses_defaults_for_the_options() {
        let arguments = parse(&["debug-events", "2026-10-17"]).unwrap();
        let Some(Command::DebugEvents(options)) = &arguments.command else {
            panic!("{arguments:?}");
        };
        assert_eq!(options.date, date(2026, 10, 17));
        assert!(!options.refresh);
        assert_eq!(options.range_start, None);
        assert_eq!(options.range_end, None);
        assert!(!arguments.use_mock());
        assert!(arguments.is_logging_command());
    }

    #[test]
    fn debug_events_takes_each_option() {
        let arguments = parse(&[
            "debug-events",
            "2026-10-17",
            "--refresh",
            "--range-start",
            "2026-10-01",
            "--range-end",
            "2026-11-01",
            "--mock",
        ])
        .unwrap();
        let Some(Command::DebugEvents(DebugEventsArgs {
            date: day,
            refresh,
            range_start,
            range_end,
            mock,
        })) = arguments.command
        else {
            panic!("{arguments:?}");
        };
        assert_eq!(day, date(2026, 10, 17));
        assert!(refresh);
        assert_eq!(range_start, Some(date(2026, 10, 1)));
        assert_eq!(range_end, Some(date(2026, 11, 1)));
        assert!(mock);
    }

    #[test]
    fn debug_events_refuses_a_date_in_another_format() {
        for arguments in [
            &["debug-events", "17.10.2026"][..],
            &["debug-events", "2026-13-01"],
            &["debug-events", "2026-10-17", "--range-start", "tomorrow"],
            &["debug-events", "2026-10-17", "--range-end", "2026-02-30"],
        ] {
            let error = parse(arguments).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::ValueValidation, "{arguments:?}");
            assert!(
                error.to_string().contains("the date must use YYYY-MM-DD"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_bad_range_date_names_its_option() {
        let error = parse(&["debug-events", "2026-10-17", "--range-start", "x"]).unwrap_err();
        assert!(error.to_string().contains("--range-start"), "{error}");
    }

    #[test]
    fn debug_events_needs_a_date() {
        let error = parse(&["debug-events"]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::MissingRequiredArgument);
        assert!(error.use_stderr());
    }

    #[test]
    fn cache_takes_info_vacuum_or_prune() {
        for (name, action) in [
            ("info", CacheAction::Info),
            ("vacuum", CacheAction::Vacuum),
            ("prune", CacheAction::Prune),
        ] {
            let arguments = parse(&["cache", name]).unwrap();
            assert!(
                matches!(arguments.command, Some(Command::Cache { action: parsed }) if parsed == action),
                "{name}"
            );
            assert!(arguments.is_logging_command());
        }
    }

    #[test]
    fn cache_needs_a_known_action() {
        assert!(parse(&["cache"]).unwrap_err().use_stderr());
        let error = parse(&["cache", "clear"]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidSubcommand);
    }

    #[test]
    fn config_path_writes_no_log() {
        let arguments = parse(&["config", "path"]).unwrap();
        assert!(matches!(
            arguments.command,
            Some(Command::Config {
                action: ConfigAction::Path
            })
        ));
        assert!(!arguments.is_logging_command());
        assert!(parse(&["config"]).unwrap_err().use_stderr());
    }

    #[test]
    fn an_unknown_argument_is_an_error_and_does_not_start_the_tui() {
        for arguments in [&["--demo"][..], &["calendar"], &["doctor", "--refresh"]] {
            let error = parse(arguments).unwrap_err();
            assert!(error.use_stderr(), "{arguments:?}");
        }
    }

    #[test]
    fn version_shows_the_name_and_the_package_version() {
        for flag in ["--version", "-V"] {
            let error = parse(&[flag]).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::DisplayVersion);
            assert!(!error.use_stderr());
            assert_eq!(
                error.to_string(),
                format!("agendr {}\n", env!("CARGO_PKG_VERSION"))
            );
        }
    }

    #[test]
    fn help_goes_to_stdout() {
        for flag in ["--help", "-h"] {
            let error = parse(&[flag]).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::DisplayHelp);
            assert!(!error.use_stderr());
        }
    }

    #[test]
    fn help_lists_the_commands_and_the_options() {
        insta::assert_snapshot!(Cli::command().render_help().to_string());
    }

    #[test]
    fn debug_events_help_lists_the_date_and_the_options() {
        let mut command = Cli::command();
        // `build` gives the subcommand the `agendr` prefix in its usage line.
        command.build();
        let debug_events = command.find_subcommand_mut("debug-events").unwrap();
        insta::assert_snapshot!(debug_events.render_help().to_string());
    }
}
