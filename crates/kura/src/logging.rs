use chrono::{DateTime, Local, Utc};
use std::any::Any;
use std::borrow::Cow;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::time::ChronoLocal;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const DEFAULT_LOG_FILTER: &str = "warn,kura=info,kura_core=info";
const LOG_DIR_ENV: &str = "KURA_LOG_DIR";
const RUST_LOG_ENV: &str = "RUST_LOG";
const LOG_FILE_PREFIX: &str = "kura";
const LOG_FILE_SUFFIX: &str = "log";
const MAX_LOG_FILES: usize = 14;
const TIMESTAMP_FORMAT: &str = "%Y-%m-%dT%H:%M:%S%.3f%:z";

/// Keeps the non-blocking log writer thread alive and flushes buffered logs on drop.
pub(crate) struct LoggingGuard {
    _file_guard: Option<WorkerGuard>,
}

/// Initializes global `tracing` logging (daily rotating file + debug stderr) and a panic hook.
///
/// Falls back safely when log directory creation, file appender setup, or subscriber
/// registration fails so logging initialization never blocks application startup.
pub(crate) fn init() -> LoggingGuard {
    let raw_filter = std::env::var(RUST_LOG_ENV).ok();
    let (env_filter, filter_warning) = build_env_filter(raw_filter.as_deref());

    let override_dir = std::env::var(LOG_DIR_ENV).ok();
    let log_dir = resolve_log_dir_path(override_dir.as_deref(), dirs::data_local_dir());

    let (file_writer, file_guard, file_error) = match log_dir.as_deref() {
        Some(dir) => match create_file_appender(dir) {
            Ok((writer, guard)) => (Some(writer), Some(guard), None),
            Err(err) => (None, None, Some(err)),
        },
        None => (
            None,
            None,
            Some("Local app data directory is unavailable".to_string()),
        ),
    };

    let timer = ChronoLocal::new(TIMESTAMP_FORMAT.to_string());
    let file_layer = file_writer.map(|writer| {
        tracing_subscriber::fmt::layer()
            .with_writer(writer)
            .with_ansi(false)
            .with_timer(timer.clone())
    });
    let console_layer = cfg!(debug_assertions).then(|| {
        tracing_subscriber::fmt::layer()
            .with_writer(std::io::stderr)
            .with_timer(timer)
    });

    let init_result = tracing_subscriber::registry()
        .with(env_filter)
        .with(file_layer)
        .with(console_layer)
        .try_init();

    if init_result.is_ok() {
        if let Some(warning) = filter_warning {
            tracing::warn!("{warning}");
        }
        if let Some(err) = file_error {
            tracing::warn!(error = %err, "Failed to initialize file logging; continuing without log file");
        }
    }

    install_panic_hook(log_dir);

    LoggingGuard {
        _file_guard: file_guard,
    }
}

fn resolve_log_dir_path(
    override_dir: Option<&str>,
    data_local_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(custom) = override_dir.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(custom));
    }

    data_local_dir.map(|dir| dir.join("kura").join("logs"))
}

fn build_env_filter(raw_filter: Option<&str>) -> (EnvFilter, Option<String>) {
    let Some(spec) = raw_filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return (EnvFilter::new(DEFAULT_LOG_FILTER), None);
    };

    match EnvFilter::try_new(spec) {
        Ok(filter) => (filter, None),
        Err(err) => (
            EnvFilter::new(DEFAULT_LOG_FILTER),
            Some(format!(
                "Invalid {RUST_LOG_ENV} filter '{spec}', falling back to default: {err}"
            )),
        ),
    }
}

fn create_file_appender(log_dir: &Path) -> Result<(NonBlocking, WorkerGuard), String> {
    fs::create_dir_all(log_dir)
        .map_err(|err| format!("Failed to create log directory: {}", err))?;

    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_FILE_PREFIX)
        .filename_suffix(LOG_FILE_SUFFIX)
        .max_log_files(MAX_LOG_FILES)
        .build(log_dir)
        .map_err(|err| format!("Failed to initialize rolling file appender: {}", err))?;

    Ok(tracing_appender::non_blocking(appender))
}

fn install_panic_hook(log_dir: Option<PathBuf>) {
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let current_thread = std::thread::current();
        let thread_name = current_thread.name().unwrap_or("<unnamed>");
        let location = format_panic_location(panic_info);
        let payload = format_panic_payload(panic_info.payload());

        tracing::error!(
            thread = thread_name,
            location = %location,
            payload = %payload,
            "Unhandled panic"
        );

        // Best-effort synchronous append ensures panic details reach disk even on
        // FFI or abort termination where the non_blocking worker thread cannot flush.
        if let Some(dir) = log_dir.as_deref() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "best-effort write inside panic hook"
            )]
            let _ = append_panic_record_to_dir(
                dir,
                Utc::now(),
                Local::now(),
                thread_name,
                &location,
                &payload,
            );
        }

        previous_hook(panic_info);
    }));
}

fn append_panic_record_to_dir(
    log_dir: &Path,
    now_utc: DateTime<Utc>,
    now_local: DateTime<Local>,
    thread_name: &str,
    location: &str,
    payload: &str,
) -> io::Result<PathBuf> {
    fs::create_dir_all(log_dir)?;
    let path = log_dir.join(daily_log_filename(now_utc));
    let timestamp = now_local.format(TIMESTAMP_FORMAT);
    let line = format!(
        "{timestamp} ERROR panic: thread={thread_name} location={location} payload={payload}\n"
    );

    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    file.write_all(line.as_bytes())?;
    file.flush()?;
    Ok(path)
}

fn daily_log_filename(now_utc: DateTime<Utc>) -> String {
    // Match `tracing_appender::rolling::Rotation::DAILY`, which partitions files by UTC date.
    format!(
        "{LOG_FILE_PREFIX}.{}.{LOG_FILE_SUFFIX}",
        now_utc.format("%Y-%m-%d")
    )
}

fn format_panic_location(panic_info: &PanicHookInfo<'_>) -> String {
    match panic_info.location() {
        Some(loc) => format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
        None => "<unknown>".to_string(),
    }
}

fn format_panic_payload(payload: &(dyn Any + Send)) -> Cow<'_, str> {
    if let Some(msg) = payload.downcast_ref::<&'static str>() {
        Cow::Borrowed(*msg)
    } else if let Some(msg) = payload.downcast_ref::<String>() {
        Cow::Borrowed(msg.as_str())
    } else {
        Cow::Borrowed("<non-string panic payload>")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(name: &str) -> Self {
            let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "kura_logging_test_{}_{}_{}",
                std::process::id(),
                id,
                name
            ));
            if path.exists() {
                fs::remove_dir_all(&path).expect("failed to clean stale temp test dir");
            }
            fs::create_dir_all(&path).expect("failed to create temp test dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "best-effort cleanup in test fixture Drop"
            )]
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn uses_override_log_dir_when_set_and_non_empty() {
        let resolved = resolve_log_dir_path(
            Some("  fixtures/custom_logs  "),
            Some(PathBuf::from("local_app_data")),
        );
        assert_eq!(resolved, Some(PathBuf::from("fixtures/custom_logs")));
    }

    #[test]
    fn resolves_local_app_data_logs_dir_when_override_is_unset_or_blank() {
        let local_dir = Some(PathBuf::from("local_app_data"));
        let expected = Some(PathBuf::from("local_app_data").join("kura").join("logs"));

        assert_eq!(resolve_log_dir_path(None, local_dir.clone()), expected);
        assert_eq!(resolve_log_dir_path(Some(""), local_dir.clone()), expected);
        assert_eq!(resolve_log_dir_path(Some("   "), local_dir), expected);
    }

    #[test]
    fn returns_none_when_neither_override_nor_local_app_data_is_available() {
        assert_eq!(resolve_log_dir_path(None, None), None);
    }

    #[test]
    fn build_env_filter_uses_default_when_unset_or_blank() {
        let expected = EnvFilter::new(DEFAULT_LOG_FILTER).to_string();

        let (filter, warning) = build_env_filter(None);
        assert!(warning.is_none());
        assert_eq!(filter.to_string(), expected);
        assert!(filter.to_string().contains("kura=info"));
        assert!(filter.to_string().contains("kura_core=info"));

        let (blank_filter, blank_warning) = build_env_filter(Some("   "));
        assert!(blank_warning.is_none());
        assert_eq!(blank_filter.to_string(), expected);
    }

    #[test]
    fn build_env_filter_accepts_custom_directive_and_falls_back_on_invalid() {
        let expected_default = EnvFilter::new(DEFAULT_LOG_FILTER).to_string();

        let (custom, warning) = build_env_filter(Some("error,kura=debug"));
        assert!(warning.is_none());
        assert!(custom.to_string().contains("kura=debug"));

        let (fallback, invalid_warning) = build_env_filter(Some("kura=[invalid"));
        assert!(invalid_warning.is_some());
        assert_eq!(fallback.to_string(), expected_default);
    }

    #[test]
    fn create_file_appender_writes_daily_log_and_flushes_on_guard_drop() {
        let temp = TempTestDir::new("appender_flush");
        let log_dir = temp.path().join("logs");

        let (mut writer, guard) =
            create_file_appender(&log_dir).expect("create_file_appender should succeed");
        writeln!(writer, "hello kura log").expect("write to non_blocking should succeed");
        drop(guard);

        let expected_file = log_dir.join(daily_log_filename(Utc::now()));
        let contents = fs::read_to_string(&expected_file).expect("daily log file should exist");
        assert!(contents.contains("hello kura log"));
    }

    #[test]
    fn create_file_appender_returns_err_when_target_is_an_existing_file() {
        let temp = TempTestDir::new("appender_err");
        let file_path = temp.path().join("not_a_directory");
        fs::write(&file_path, "occupy path").expect("failed to create blocking file");

        let result = create_file_appender(&file_path);
        assert!(result.is_err());
    }

    #[test]
    fn append_panic_record_writes_synchronously_to_daily_log() {
        let temp = TempTestDir::new("panic_append");
        let log_dir = temp.path().join("logs");
        let now_utc = Utc.with_ymd_and_hms(2026, 12, 12, 7, 30, 0).unwrap();
        let now_local = Local.with_ymd_and_hms(2026, 12, 12, 16, 30, 0).unwrap();

        let written_path = append_panic_record_to_dir(
            &log_dir,
            now_utc,
            now_local,
            "main",
            "crates/kura/src/main.rs:10:5",
            "boom",
        )
        .expect("append_panic_record_to_dir should succeed");

        assert_eq!(written_path, log_dir.join("kura.2026-12-12.log"));
        let contents = fs::read_to_string(&written_path).expect("panic log should be readable");
        assert!(contents.contains("ERROR panic: thread=main"));
        assert!(contents.contains("location=crates/kura/src/main.rs:10:5"));
        assert!(contents.contains("payload=boom"));
    }

    #[test]
    fn format_panic_payload_handles_str_string_and_unknown_types() {
        let static_str: &'static str = "static panic";
        assert_eq!(format_panic_payload(&static_str), "static panic");

        let owned = String::from("owned panic");
        assert_eq!(format_panic_payload(&owned), "owned panic");

        let numeric = 42_u32;
        assert_eq!(format_panic_payload(&numeric), "<non-string panic payload>");
    }
}
