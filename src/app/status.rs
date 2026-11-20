//! The status text: one transient notice or error, its expiry, and the range or backend state
//! of the sync text.

use crate::{
    app::{App, Clock, VisibleRangeState},
    backend::BackendState,
};
use jiff::{SignedDuration, ZonedDateTime};
use std::time::Instant;

/// A status text disappears from the omnibox after this time.
const STATUS_LIFETIME: SignedDuration = SignedDuration::from_secs(8);

/// Tells a confirmation from a problem, because the omnibox gives them other colors and the
/// error comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    /// A confirmation or a hint, for example "Event created".
    Notice,
    /// A problem that the user must see before any backend state.
    Error,
}

/// One status message and the time of its write, so that the omnibox can expire it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusLine {
    /// The text for the omnibox.
    pub text: String,
    /// The kind selects the color and the priority.
    pub kind: StatusKind,
    /// The time of the write, read from `App::clock`.
    pub since: ZonedDateTime,
    /// The monotonic mark of the write. Only `Clock::System` sets it.
    started: Option<Instant>,
}

impl StatusLine {
    /// Keeps the expiry rule in one place for the omnibox and the tests. On the system clock,
    /// the monotonic mark measures the age, so that a wall clock jump cannot extend it.
    fn is_visible_on(&self, clock: &Clock) -> bool {
        match (clock, self.started) {
            (Clock::System, Some(started)) => SignedDuration::try_from(started.elapsed())
                .is_ok_and(|elapsed| elapsed < STATUS_LIFETIME),
            _ => clock.zoned_now().duration_since(&self.since) < STATUS_LIFETIME,
        }
    }
}

/// One visible status text. The omnibox shows a notice or an error while no question and no
/// typed line take it. A range or backend state shows only in the sync state of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisibleStatus<'a> {
    /// A status error. It shows in the error color.
    Error(&'a str),
    /// A range or backend state. `failed` tells a failure from work in progress.
    Backend {
        /// The fixed text of the backend state.
        text: &'static str,
        /// Is true when the backend state is a failure.
        failed: bool,
    },
    /// A status notice. It shows in the text color.
    Notice(&'a str),
}

impl App {
    /// Shows a confirmation, so that every write of a notice uses the same clock.
    pub fn set_notice(&mut self, text: impl Into<String>) {
        self.set_status(text.into(), StatusKind::Notice);
    }

    /// Shows a problem, so that every write of an error uses the same clock.
    pub fn set_error(&mut self, text: impl Into<String>) {
        self.set_status(text.into(), StatusKind::Error);
    }

    /// Removes the status text, so that the omnibox shows the typed line or nothing.
    pub fn clear_status(&mut self) {
        self.status = None;
    }

    /// Gives the last status text, also after its expiry, so that a test can read its kind.
    pub const fn status(&self) -> Option<&StatusLine> {
        self.status.as_ref()
    }

    /// Gives the most important text by priority, so that a test reads one state. An error
    /// comes first. A range or backend state comes next. A notice comes last.
    pub fn visible_status(&self) -> Option<VisibleStatus<'_>> {
        let current = self
            .status
            .as_ref()
            .filter(|status| status.is_visible_on(&self.clock));
        if let Some(status) = current.filter(|status| status.kind == StatusKind::Error) {
            return Some(VisibleStatus::Error(&status.text));
        }
        if let Some((text, failed)) = self.backend_status() {
            return Some(VisibleStatus::Backend { text, failed });
        }
        current.map(|status| VisibleStatus::Notice(&status.text))
    }

    /// Holds the expiry rule of the notice or the error, so that the omnibox only formats it.
    /// The range and backend states do not hide it, because the sync text shows them.
    pub fn visible_message(&self) -> Option<VisibleStatus<'_>> {
        self.status
            .as_ref()
            .filter(|status| status.is_visible_on(&self.clock))
            .map(|status| match status.kind {
                StatusKind::Error => VisibleStatus::Error(&status.text),
                StatusKind::Notice => VisibleStatus::Notice(&status.text),
            })
    }

    /// Writes the status with the time of `App::clock`, so that a fixed clock fixes the expiry.
    fn set_status(&mut self, text: String, kind: StatusKind) {
        self.status = Some(StatusLine {
            text,
            kind,
            since: self.clock.zoned_now(),
            started: self.clock.monotonic(),
        });
    }

    /// Names the range or backend state for the sync text. `true` marks a failure.
    pub const fn backend_status(&self) -> Option<(&'static str, bool)> {
        if matches!(self.visible_range_state, VisibleRangeState::Failed(_)) {
            Some(("RANGE FAILED · R retry", true))
        } else if matches!(self.backend.state, BackendState::ProtocolMismatch) {
            Some(("BACKEND PROTOCOL MISMATCH", true))
        } else if matches!(self.backend.state, BackendState::PermissionDenied) {
            Some(("CALENDAR PERMISSION DENIED", true))
        } else if matches!(self.backend.state, BackendState::Failed) {
            Some(("BACKEND FAILED", true))
        } else if matches!(self.backend.state, BackendState::Disconnected) {
            Some(("BACKEND DISCONNECTED", true))
        } else if matches!(self.backend.state, BackendState::Restarting) {
            Some(("BACKEND RESTARTING", false))
        } else if matches!(self.visible_range_state, VisibleRangeState::Loading) {
            Some(("LOADING RANGE", false))
        } else if self.backend.syncing {
            Some(("SYNCING", false))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_time::{berlin, zoned};
    use crate::{config::Config, model::Snapshot};
    use jiff::civil::date;
    use std::time::Duration;

    /// Builds an app on a fixed clock, so that a test can move the time.
    fn app_at(seconds: i64) -> App {
        let start = zoned(&berlin(), date(2026, 9, 15).at(10, 0, 0, 0));
        let mut app = App::with_clock(
            Config::default(),
            Snapshot::default(),
            Clock::Fixed(start + SignedDuration::from_secs(seconds)),
        );
        app.backend.state = BackendState::Connected;
        app
    }

    #[test]
    fn a_status_expires_after_eight_seconds_on_the_app_clock() {
        let mut app = app_at(0);
        app.set_notice("Event created");
        assert_eq!(
            app.visible_status(),
            Some(VisibleStatus::Notice("Event created"))
        );
        app.clock = app_at(7).clock;
        assert_eq!(
            app.visible_status(),
            Some(VisibleStatus::Notice("Event created"))
        );
        app.clock = app_at(8).clock;
        assert_eq!(app.visible_status(), None);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Event created"),
            "the expiry hides the text but keeps it"
        );
    }

    #[test]
    fn a_wall_clock_jump_back_does_not_extend_a_status_on_the_system_clock() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.backend.state = BackendState::Connected;
        app.set_notice("Event created");
        assert_eq!(
            app.visible_status(),
            Some(VisibleStatus::Notice("Event created"))
        );
        let status = app.status.as_mut().unwrap();
        // After the write, the wall clock moves back by 1 h and the monotonic clock runs 9 s.
        status.since = Clock::System.zoned_now() + SignedDuration::from_hours(1);
        status.started = Instant::now().checked_sub(Duration::from_secs(9));
        assert!(
            status.started.is_some(),
            "the monotonic clock runs for more than 9 s"
        );
        assert_eq!(app.visible_status(), None);
    }

    #[test]
    fn a_status_on_a_fixed_clock_has_no_monotonic_mark() {
        let mut app = app_at(0);
        app.set_notice("Event created");
        assert_eq!(app.status().and_then(|status| status.started), None);
    }

    #[test]
    fn an_error_hides_the_backend_state_and_the_backend_state_hides_a_notice() {
        let mut app = app_at(0);
        app.backend.syncing = true;
        app.set_notice("Event created");
        assert_eq!(
            app.visible_status(),
            Some(VisibleStatus::Backend {
                text: "SYNCING",
                failed: false
            })
        );
        app.set_error("Permission denied");
        assert_eq!(
            app.visible_status(),
            Some(VisibleStatus::Error("Permission denied"))
        );
        app.clear_status();
        app.backend.syncing = false;
        assert_eq!(app.visible_status(), None);
    }

    #[test]
    fn the_message_text_ignores_the_backend_state_and_expires() {
        let mut app = app_at(0);
        assert_eq!(app.visible_message(), None);
        app.backend.syncing = true;
        app.set_notice("Event created");
        assert_eq!(
            app.visible_message(),
            Some(VisibleStatus::Notice("Event created"))
        );
        assert_eq!(app.backend_status(), Some(("SYNCING", false)));
        app.set_error("Permission denied");
        assert_eq!(
            app.visible_message(),
            Some(VisibleStatus::Error("Permission denied"))
        );
        app.clock = app_at(9).clock;
        assert_eq!(app.visible_message(), None);
    }

    #[test]
    fn each_backend_failure_state_names_itself_in_the_status_bar() {
        let mut app = app_at(0);
        let cases = [
            (BackendState::ProtocolMismatch, "BACKEND PROTOCOL MISMATCH"),
            (BackendState::PermissionDenied, "CALENDAR PERMISSION DENIED"),
            (BackendState::Failed, "BACKEND FAILED"),
            (BackendState::Disconnected, "BACKEND DISCONNECTED"),
        ];
        for (state, text) in cases {
            app.backend.state = state;
            assert_eq!(app.backend_status(), Some((text, true)));
        }
    }
}
