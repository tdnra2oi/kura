use jiff::{Timestamp, ZonedDateTime};
use std::any::Any;
use std::borrow::Cow;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use tracing::Subscriber;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;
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
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "held for Drop side effect to flush non-blocking log writer"
        )
    )]
    file_guard: Option<WorkerGuard>,
}

impl LoggingGuard {
    #[cfg(test)]
    fn has_file_guard(&self) -> bool {
        self.file_guard.is_some()
    }
}

/// Initializes global `tracing` logging (daily rotating file + debug stderr) and a panic hook.
///
/// Falls back safely when log directory creation, file appender setup, or subscriber
/// registration fails so logging initialization never blocks application startup.
pub(crate) fn init() -> LoggingGuard {
    let raw_filter = std::env::var(RUST_LOG_ENV).ok();
    let override_dir = std::env::var(LOG_DIR_ENV).ok();
    let log_dir = resolve_log_dir_path(override_dir.as_deref(), dirs::data_local_dir());

    let BuiltLogging {
        subscriber,
        guard,
        warnings,
    } = build_subscriber(raw_filter.as_deref(), log_dir.as_deref());

    if subscriber.try_init().is_ok() {
        warnings.emit();
    }

    install_panic_hook(log_dir);

    guard
}

struct BuiltLogging<S> {
    subscriber: S,
    guard: LoggingGuard,
    warnings: InitWarnings,
}

struct InitWarnings {
    filter_warning: Option<String>,
    file_error: Option<String>,
}

impl InitWarnings {
    fn emit(&self) {
        if let Some(warning) = self.filter_warning.as_deref() {
            tracing::warn!("{warning}");
        }
        if let Some(err) = self.file_error.as_deref() {
            tracing::warn!(
                error = %err,
                "Failed to initialize file logging; continuing without log file"
            );
        }
    }
}

#[derive(Clone, Copy)]
struct LocalJiffTimer;

impl FormatTime for LocalJiffTimer {
    fn format_time(&self, w: &mut Writer<'_>) -> fmt::Result {
        write!(w, "{}", ZonedDateTime::now().strftime(TIMESTAMP_FORMAT))
    }
}

fn build_subscriber(
    raw_filter: Option<&str>,
    log_dir: Option<&Path>,
) -> BuiltLogging<impl Subscriber + Send + Sync + 'static> {
    build_subscriber_with_console(
        raw_filter,
        log_dir,
        cfg!(debug_assertions).then_some(std::io::stderr),
    )
}

fn build_subscriber_with_console<W>(
    raw_filter: Option<&str>,
    log_dir: Option<&Path>,
    console_writer: Option<W>,
) -> BuiltLogging<impl Subscriber + Send + Sync + 'static>
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let (env_filter, filter_warning) = build_env_filter(raw_filter);

    let (file_writer, file_guard, file_error) = match log_dir {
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

    let file_layer = file_writer.map(|writer| {
        tracing_subscriber::fmt::layer()
            .with_writer(writer)
            .with_ansi(false)
            .with_timer(LocalJiffTimer)
    });
    let console_layer = console_writer.map(|writer| {
        tracing_subscriber::fmt::layer()
            .with_writer(writer)
            .with_timer(LocalJiffTimer)
    });

    let subscriber = tracing_subscriber::registry()
        .with(env_filter)
        .with(file_layer)
        .with(console_layer);

    BuiltLogging {
        subscriber,
        guard: LoggingGuard { file_guard },
        warnings: InitWarnings {
            filter_warning,
            file_error,
        },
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
    fs::create_dir_all(log_dir).map_err(|err| format!("Failed to create log directory: {err}"))?;

    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_FILE_PREFIX)
        .filename_suffix(LOG_FILE_SUFFIX)
        .max_log_files(MAX_LOG_FILES)
        .build(log_dir)
        .map_err(|err| format!("Failed to initialize rolling file appender: {err}"))?;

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
            let now = ZonedDateTime::now();
            #[expect(
                clippy::let_underscore_must_use,
                reason = "best-effort write inside panic hook"
            )]
            let _ = append_panic_record_to_dir(dir, &now, thread_name, &location, &payload);
        }

        previous_hook(panic_info);
    }));
}

fn append_panic_record_to_dir(
    log_dir: &Path,
    now: &ZonedDateTime,
    thread_name: &str,
    location: &str,
    payload: &str,
) -> io::Result<PathBuf> {
    fs::create_dir_all(log_dir)?;
    let path = log_dir.join(daily_log_filename(now.timestamp()));
    let timestamp = now.strftime(TIMESTAMP_FORMAT);
    let line = format!(
        "{timestamp} ERROR panic: thread={thread_name} location={location} payload={payload}\n"
    );

    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    file.write_all(line.as_bytes())?;
    file.flush()?;
    Ok(path)
}

fn daily_log_filename(now_utc: Timestamp) -> String {
    // Match `tracing_appender::rolling::Rotation::DAILY`, which partitions files by UTC date.
    format!(
        "{LOG_FILE_PREFIX}.{}.{LOG_FILE_SUFFIX}",
        now_utc.strftime("%Y-%m-%d")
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
    use jiff::tz::{TimeZone, offset};
    use std::sync::{Arc, Mutex};
    use tempfile::TempDir;

    #[derive(Clone, Default)]
    struct SharedBuffer {
        bytes: Arc<Mutex<Vec<u8>>>,
    }

    impl SharedBuffer {
        fn contents(&self) -> String {
            let guard = self
                .bytes
                .lock()
                .expect("buffer lock should not be poisoned");
            String::from_utf8(guard.clone()).expect("log output should be valid UTF-8")
        }
    }

    struct SharedBufferWriter {
        bytes: Arc<Mutex<Vec<u8>>>,
    }

    impl Write for SharedBufferWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let mut guard = self
                .bytes
                .lock()
                .expect("buffer lock should not be poisoned");
            guard.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for SharedBuffer {
        type Writer = SharedBufferWriter;

        fn make_writer(&'a self) -> Self::Writer {
            SharedBufferWriter {
                bytes: Arc::clone(&self.bytes),
            }
        }
    }

    #[test]
    fn subscriber_writes_filtered_events_to_daily_log_with_default_filter() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let log_dir = temp.path().join("logs");

        let BuiltLogging {
            subscriber,
            guard,
            warnings,
        } = build_subscriber_with_console(None, Some(&log_dir), None::<SharedBuffer>);

        assert!(warnings.filter_warning.is_none());
        assert!(warnings.file_error.is_none());
        assert!(guard.has_file_guard());

        tracing::subscriber::with_default(subscriber, || {
            warnings.emit();
            tracing::info!("kura info visible");
            tracing::warn!("kura warn visible");
            tracing::debug!("kura debug hidden");
            tracing::info!(target: "kura_core::session", "core info visible");
            tracing::info!(target: "external_dep", "external info hidden");
            tracing::warn!(target: "external_dep", "external warn visible");
        });
        drop(guard);

        let expected_file = log_dir.join(daily_log_filename(Timestamp::now()));
        let contents = fs::read_to_string(&expected_file).expect("daily log file should exist");
        assert!(contents.contains("INFO"));
        assert!(contents.contains("kura info visible"));
        assert!(contents.contains("WARN"));
        assert!(contents.contains("kura warn visible"));
        assert!(contents.contains("core info visible"));
        assert!(contents.contains("external warn visible"));
        assert!(!contents.contains("kura debug hidden"));
        assert!(!contents.contains("external info hidden"));
        assert!(!contents.contains("\x1b["));
    }

    #[test]
    fn subscriber_applies_custom_env_filter_directives() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let log_dir = temp.path().join("logs");

        let BuiltLogging {
            subscriber,
            guard,
            warnings,
        } = build_subscriber_with_console(
            Some("error,kura=debug"),
            Some(&log_dir),
            None::<SharedBuffer>,
        );

        assert!(warnings.filter_warning.is_none());
        assert!(warnings.file_error.is_none());

        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!("kura debug enabled");
            tracing::warn!(target: "external_dep", "external warn hidden");
            tracing::error!(target: "external_dep", "external error visible");
        });
        drop(guard);

        let expected_file = log_dir.join(daily_log_filename(Timestamp::now()));
        let contents = fs::read_to_string(&expected_file).expect("daily log file should exist");
        assert!(contents.contains("DEBUG"));
        assert!(contents.contains("kura debug enabled"));
        assert!(contents.contains("ERROR"));
        assert!(contents.contains("external error visible"));
        assert!(!contents.contains("external warn hidden"));
    }

    #[test]
    fn subscriber_logs_warning_and_falls_back_to_default_filter_on_invalid_spec() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let log_dir = temp.path().join("logs");

        let BuiltLogging {
            subscriber,
            guard,
            warnings,
        } = build_subscriber_with_console(
            Some("kura=[invalid"),
            Some(&log_dir),
            None::<SharedBuffer>,
        );

        assert!(warnings.filter_warning.is_some());
        assert!(warnings.file_error.is_none());

        tracing::subscriber::with_default(subscriber, || {
            warnings.emit();
            tracing::info!("fallback info visible");
            tracing::debug!("fallback debug hidden");
        });
        drop(guard);

        let expected_file = log_dir.join(daily_log_filename(Timestamp::now()));
        let contents = fs::read_to_string(&expected_file).expect("daily log file should exist");
        assert!(contents.contains("Invalid RUST_LOG filter 'kura=[invalid'"));
        assert!(contents.contains("fallback info visible"));
        assert!(!contents.contains("fallback debug hidden"));
    }

    #[test]
    fn subscriber_falls_back_without_file_when_log_dir_is_unavailable() {
        let console = SharedBuffer::default();

        let BuiltLogging {
            subscriber,
            guard,
            warnings,
        } = build_subscriber_with_console(None, None, Some(console.clone()));

        assert!(warnings.filter_warning.is_none());
        assert_eq!(
            warnings.file_error.as_deref(),
            Some("Local app data directory is unavailable")
        );
        assert!(!guard.has_file_guard());

        tracing::subscriber::with_default(subscriber, || {
            warnings.emit();
            tracing::info!("console only info visible");
            tracing::debug!("console only debug hidden");
        });
        drop(guard);

        let output = console.contents();
        assert!(output.contains("Failed to initialize file logging; continuing without log file"));
        assert!(output.contains("Local app data directory is unavailable"));
        assert!(output.contains("console only info visible"));
        assert!(!output.contains("console only debug hidden"));
    }

    #[test]
    fn subscriber_falls_back_without_file_when_file_appender_fails() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let file_path = temp.path().join("not_a_directory");
        fs::write(&file_path, "occupy path").expect("failed to create blocking file");
        let console = SharedBuffer::default();

        let BuiltLogging {
            subscriber,
            guard,
            warnings,
        } = build_subscriber_with_console(None, Some(&file_path), Some(console.clone()));

        assert!(warnings.filter_warning.is_none());
        assert!(warnings.file_error.is_some());
        assert!(!guard.has_file_guard());

        tracing::subscriber::with_default(subscriber, || {
            warnings.emit();
            tracing::info!("still logging after file error");
            tracing::debug!("still filtered after file error");
        });
        drop(guard);

        let output = console.contents();
        assert!(output.contains("Failed to initialize file logging; continuing without log file"));
        assert!(output.contains("still logging after file error"));
        assert!(!output.contains("still filtered after file error"));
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
        let temp = TempDir::new().expect("failed to create temp test dir");
        let log_dir = temp.path().join("logs");

        let (mut writer, guard) =
            create_file_appender(&log_dir).expect("create_file_appender should succeed");
        writeln!(writer, "hello kura log").expect("write to non_blocking should succeed");
        drop(guard);

        let expected_file = log_dir.join(daily_log_filename(Timestamp::now()));
        let contents = fs::read_to_string(&expected_file).expect("daily log file should exist");
        assert!(contents.contains("hello kura log"));
    }

    #[test]
    fn create_file_appender_returns_err_when_target_is_an_existing_file() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let file_path = temp.path().join("not_a_directory");
        fs::write(&file_path, "occupy path").expect("failed to create blocking file");

        let result = create_file_appender(&file_path);
        assert!(result.is_err());
    }

    #[test]
    fn local_jiff_timer_formats_iso8601_with_millis_and_offset() {
        let mut output = String::new();
        let mut writer = Writer::new(&mut output);
        LocalJiffTimer
            .format_time(&mut writer)
            .expect("LocalJiffTimer::format_time should succeed");

        // Expected shape: YYYY-MM-DDTHH:MM:SS.mmm±HH:MM (29 ASCII bytes).
        assert_eq!(output.len(), 29, "unexpected timestamp format: {output}");
        assert_eq!(&output[4..5], "-");
        assert_eq!(&output[7..8], "-");
        assert_eq!(&output[10..11], "T");
        assert_eq!(&output[13..14], ":");
        assert_eq!(&output[16..17], ":");
        assert_eq!(&output[19..20], ".");
        assert!(
            matches!(&output[23..24], "+" | "-"),
            "missing sign in offset: {output}"
        );
        assert_eq!(&output[26..27], ":");
        assert!(
            output.parse::<Timestamp>().is_ok(),
            "formatted timestamp should be valid RFC 3339 / ISO 8601: {output}"
        );
    }

    #[test]
    fn append_panic_record_writes_synchronously_to_daily_log() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let log_dir = temp.path().join("logs");
        let now_utc: Timestamp = "2026-12-12T07:30:00Z"
            .parse()
            .expect("fixed UTC timestamp should parse");
        let now_local = now_utc.to_zoned_datetime(TimeZone::fixed(offset(9)));

        let written_path = append_panic_record_to_dir(
            &log_dir,
            &now_local,
            "main",
            "crates/kura/src/main.rs:10:5",
            "boom",
        )
        .expect("append_panic_record_to_dir should succeed");

        assert_eq!(written_path, log_dir.join("kura.2026-12-12.log"));
        let contents = fs::read_to_string(&written_path).expect("panic log should be readable");
        assert_eq!(
            contents,
            "2026-12-12T16:30:00.000+09:00 ERROR panic: thread=main location=crates/kura/src/main.rs:10:5 payload=boom\n"
        );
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
