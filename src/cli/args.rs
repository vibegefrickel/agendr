//! The command-line arguments. The doc comments are the help text of clap.

#![expect(
    clippy::doc_markdown,
    reason = "clap shows the doc comments as help text, and backticks show in the terminal"
)]

use clap::{Parser, Subcommand};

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
    #[arg(long, global = true)]
    pub(crate) mock: bool,
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

/// The subcommands. Without a subcommand, agendr opens the calendar.
#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Check the configuration, the cache and the EventKit connection
    Doctor,
    /// Show the local cache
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

/// The actions of `agendr cache`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub(crate) enum CacheAction {
    /// Show the path, the size and the contents of the cache
    Info,
}

/// The actions of `agendr config`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub(crate) enum ConfigAction {
    /// Show the path of the active configuration file
    Path,
}

impl Cli {
    /// Tells if the subcommand logs to a terminal stderr.
    ///
    /// The TUI owns the screen, and `config path` writes no log.
    pub(crate) const fn is_logging_command(&self) -> bool {
        matches!(self.command, Some(Command::Doctor | Command::Cache { .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::{CacheAction, Cli, Command, ConfigAction};
    use clap::{CommandFactory as _, Parser as _, error::ErrorKind};

    /// Parses the arguments after the program name.
    fn parse(arguments: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("agendr").chain(arguments.iter().copied()))
    }

    #[test]
    fn the_argument_definitions_are_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn without_arguments_agendr_starts_the_tui_with_eventkit() {
        let arguments = parse(&[]).unwrap();
        assert!(arguments.command.is_none());
        assert!(!arguments.mock);
        assert!(!arguments.is_logging_command());
    }

    #[test]
    fn mock_starts_the_tui_with_demo_calendars() {
        let arguments = parse(&["--mock"]).unwrap();
        assert!(arguments.command.is_none());
        assert!(arguments.mock);
    }

    #[test]
    fn doctor_takes_mock_before_or_after_the_command() {
        let arguments = parse(&["doctor"]).unwrap();
        assert!(matches!(arguments.command, Some(Command::Doctor)));
        assert!(!arguments.mock);
        assert!(arguments.is_logging_command());
        assert!(parse(&["doctor", "--mock"]).unwrap().mock);
        assert!(parse(&["--mock", "doctor"]).unwrap().mock);
    }

    #[test]
    fn cache_takes_info() {
        let arguments = parse(&["cache", "info"]).unwrap();
        assert!(matches!(
            arguments.command,
            Some(Command::Cache {
                action: CacheAction::Info
            })
        ));
        assert!(arguments.is_logging_command());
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
}
