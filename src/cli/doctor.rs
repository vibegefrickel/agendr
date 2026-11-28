//! The `agendr doctor` health report.

use agendr::{
    backend::{
        CalendarBackend, EventKitBackend, IPC_PROTOCOL_VERSION, MockBackend, resolve_service,
    },
    cache::Cache,
    config::Config,
    model::CalendarCapabilities,
};
use anyhow::Result;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

/// The probe results that one doctor report shows.
struct DoctorReport<'a> {
    macos: &'a str,
    cache: &'a Cache,
    sqlite: &'a str,
    authorization: &'a str,
    calendars: &'a str,
    backend: &'a str,
    helper_path: Option<&'a Path>,
    capabilities: Option<&'a CalendarCapabilities>,
}

/// Probes the system, the cache and the backend. A failed connection still gives a report.
/// The caller gives the writer, so that the tests can read the report.
pub(crate) async fn run_doctor(
    config: &Config,
    cache: &Cache,
    use_mock: bool,
    out: &mut impl Write,
) -> Result<()> {
    let macos = macos_version();
    let sqlite = match cache.health_check() {
        Ok(()) => format!("OK (schema v{})", cache.schema_version()?),
        Err(error) => format!("FAILED: {error}"),
    };
    let helper_path = helper_path(config, use_mock);
    let backend: Arc<dyn CalendarBackend> = if use_mock {
        Arc::new(MockBackend::seeded())
    } else {
        match EventKitBackend::connect(config.service_path.as_deref()).await {
            Ok(backend) => Arc::new(backend),
            Err(error) => {
                print_doctor(
                    out,
                    &DoctorReport {
                        macos: &macos,
                        cache,
                        sqlite: &sqlite,
                        authorization: "unavailable",
                        calendars: "unavailable",
                        backend: &format!("FAILED: {error}"),
                        helper_path: helper_path.as_deref(),
                        capabilities: None,
                    },
                )?;
                return Ok(());
            }
        }
    };
    let authorization = backend.authorization_status().await.map_or_else(
        |error| format!("FAILED: {error}"),
        |status| format!("{status:?}"),
    );
    let calendars = backend.calendars().await.map_or_else(
        |error| format!("unavailable ({error})"),
        |items| items.len().to_string(),
    );
    let capabilities = backend.calendar_capabilities().await.ok();
    print_doctor(
        out,
        &DoctorReport {
            macos: &macos,
            cache,
            sqlite: &sqlite,
            authorization: &authorization,
            calendars: &calendars,
            backend: "OK",
            helper_path: helper_path.as_deref(),
            capabilities: capabilities.as_ref(),
        },
    )?;
    Ok(())
}

/// Reads the macOS version, because the report names it.
fn macos_version() -> String {
    std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map_or_else(|| "unavailable".into(), |version| version.trim().to_owned())
}

/// Finds the helper. If none exists, gives `None`. The mock needs no helper.
fn helper_path(config: &Config, use_mock: bool) -> Option<PathBuf> {
    if use_mock {
        return None;
    }
    resolve_service(config.service_path.as_deref())
}

/// Prints the same report for a connected and for an unreachable backend.
fn print_doctor(out: &mut impl Write, report: &DoctorReport<'_>) -> io::Result<()> {
    let DoctorReport {
        macos,
        cache,
        sqlite,
        authorization,
        calendars,
        backend,
        helper_path,
        capabilities,
    } = *report;
    let support = |value: Option<bool>| {
        if value == Some(true) {
            "supported"
        } else {
            "unsupported"
        }
    };
    writeln!(
        out,
        "agendr Doctor\n\nVersion                {}\nmacOS                  {macos}\nArchitecture           {}\nConfig                 {}\nDatabase               {}\nEventKit helper        {}\nCalendar permission    {authorization}\nEventKit backend       {backend}\nSQLite                 {sqlite}\nCalendars              {calendars}\nCalendar create        {}\nCalendar rename        {}\nCalendar color         {}\nCalendar delete        {}\nIPC protocol           v{}\n\nStatus: {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        Config::path().display(),
        cache.path().display(),
        helper_path.map_or_else(
            || if backend == "OK" {
                "mock backend".into()
            } else {
                "not found".into()
            },
            |path| path.display().to_string()
        ),
        support(capabilities.map(|value| value.can_create)),
        support(capabilities.map(|value| value.can_update)),
        support(capabilities.map(|value| value.can_change_color)),
        support(capabilities.map(|value| value.can_delete)),
        IPC_PROTOCOL_VERSION,
        if doctor_is_healthy(backend, authorization, sqlite) {
            "healthy"
        } else {
            "needs attention"
        }
    )
}

/// A healthy agendr has a connected backend, full calendar access and a sound cache.
fn doctor_is_healthy(backend: &str, authorization: &str, sqlite: &str) -> bool {
    backend == "OK" && authorization == "FullAccess" && !sqlite.starts_with("FAILED")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cache() -> (tempfile::TempDir, Cache) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache.sqlite3");
        let cache = Cache::open(&path).unwrap();
        (dir, cache)
    }

    #[test]
    fn a_missing_helper_has_no_path() {
        let config = Config {
            service_path: Some(PathBuf::from("/nonexistent/agendr-service")),
            ..Config::default()
        };
        // An invariant check, no regression test: with a helper build, the old code passes too.
        // A path that is no file must never be a found helper.
        assert!(helper_path(&config, false).is_none_or(|path| path.is_file()));
        assert!(helper_path(&config, true).is_none());
    }

    #[test]
    fn doctor_requires_full_calendar_access_before_reporting_healthy() {
        assert!(!doctor_is_healthy("OK", "NotDetermined", "OK (schema v3)"));
        assert!(!doctor_is_healthy("OK", "Denied", "OK (schema v3)"));
        assert!(doctor_is_healthy("OK", "FullAccess", "OK (schema v3)"));
    }

    /// Runs the doctor and gives its report as text.
    async fn doctor_report(config: &Config, cache: &Cache, use_mock: bool) -> String {
        let mut output = Vec::new();
        run_doctor(config, cache, use_mock, &mut output)
            .await
            .unwrap();
        String::from_utf8(output).unwrap()
    }

    #[tokio::test]
    async fn mock_doctor_reports_a_connected_backend_and_a_sound_cache() {
        let (_dir, cache) = temp_cache();
        let text = doctor_report(&Config::default(), &cache, true).await;
        assert!(text.contains("EventKit helper        mock backend"));
        assert!(text.contains("EventKit backend       OK"));
        assert!(text.contains("SQLite                 OK (schema v"));
        assert!(text.contains("Status: healthy"));
    }

    #[tokio::test]
    async fn run_doctor_completes_when_the_helper_cannot_start() {
        let dir = tempfile::tempdir().unwrap();
        let cache_path = dir.path().join("cache.sqlite3");
        let cache = Cache::open(&cache_path).unwrap();
        let helper_path = dir.path().join("agendr-service");
        std::fs::write(&helper_path, "not a helper").unwrap();
        let config = Config {
            service_path: Some(helper_path),
            ..Config::default()
        };
        let text = doctor_report(&config, &cache, false).await;
        assert!(text.contains("EventKit backend       FAILED: "));
        assert!(text.contains("Calendar permission    unavailable"));
        assert!(text.contains("Status: needs attention"));
    }

    #[tokio::test]
    async fn a_failed_write_of_the_report_of_an_unreachable_helper_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::open(dir.path().join("cache.sqlite3")).unwrap();
        let helper_path = dir.path().join("agendr-service");
        std::fs::write(&helper_path, "not a helper").unwrap();
        let config = Config {
            service_path: Some(helper_path),
            ..Config::default()
        };
        let mut out = crate::cli::output::tests::FailingWriter(io::ErrorKind::PermissionDenied);
        let error = run_doctor(&config, &cache, false, &mut out)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "permission denied");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_helper_whose_answers_do_not_decode_connects_and_fails_each_probe() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::open(dir.path().join("cache.sqlite3")).unwrap();
        let config = Config {
            service_path: Some(crate::cli::output::tests::answering_helper_script(
                dir.path(),
            )),
            ..Config::default()
        };
        let text = doctor_report(&config, &cache, false).await;
        assert!(text.contains("EventKit backend       OK"), "{text}");
        assert!(text.contains("Calendar permission    FAILED: "), "{text}");
        assert!(
            text.contains("Calendars              unavailable ("),
            "{text}"
        );
        assert!(
            text.contains("Calendar create        unsupported"),
            "{text}"
        );
        assert!(text.contains("Status: needs attention"), "{text}");
    }

    #[tokio::test]
    async fn run_doctor_completes_when_the_cache_is_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let cache_path = dir.path().join("cache.sqlite3");
        let cache = Cache::open(&cache_path).unwrap();
        std::fs::write(&cache_path, b"not a database").unwrap();
        assert!(cache.health_check().is_err());
        let text = doctor_report(&Config::default(), &cache, true).await;
        assert!(text.contains("SQLite                 FAILED: "));
        assert!(text.contains("Status: needs attention"));
    }

    #[test]
    fn print_doctor_shows_unsupported_capabilities() {
        let (_dir, cache) = temp_cache();
        let capabilities = CalendarCapabilities {
            can_list_sources: false,
            can_create: false,
            can_update: false,
            can_change_color: false,
            can_delete: false,
        };
        let report = DoctorReport {
            macos: "14.0",
            cache: &cache,
            sqlite: "OK (schema v3)",
            authorization: "FullAccess",
            calendars: "5",
            backend: "OK",
            helper_path: None,
            capabilities: Some(&capabilities),
        };
        let mut output = Vec::new();
        print_doctor(&mut output, &report).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("Calendar create        unsupported"));
        assert!(text.contains("Status: healthy"));
    }

    #[test]
    fn print_doctor_shows_not_found_helper_for_failed_backend() {
        let (_dir, cache) = temp_cache();
        let report = DoctorReport {
            macos: "14.0",
            cache: &cache,
            sqlite: "OK (schema v3)",
            authorization: "unavailable",
            calendars: "unavailable",
            backend: "FAILED: helper missing",
            helper_path: None,
            capabilities: None,
        };
        let mut output = Vec::new();
        print_doctor(&mut output, &report).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("EventKit helper        not found"));
        assert!(text.contains("Status: needs attention"));
    }

    #[test]
    fn print_doctor_shows_known_helper_path() {
        let dir = tempfile::tempdir().unwrap();
        let cache_path = dir.path().join("cache.sqlite3");
        let cache = Cache::open(&cache_path).unwrap();
        let helper = dir.path().join("agendr-service");
        std::fs::write(&helper, "").unwrap();
        let report = DoctorReport {
            macos: "14.0",
            cache: &cache,
            sqlite: "OK (schema v3)",
            authorization: "FullAccess",
            calendars: "5",
            backend: "OK",
            helper_path: Some(helper.as_path()),
            capabilities: None,
        };
        let mut output = Vec::new();
        print_doctor(&mut output, &report).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains(helper.to_str().unwrap()));
    }
}
