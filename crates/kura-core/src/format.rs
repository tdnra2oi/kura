use jiff::Timestamp;
use jiff::tz::TimeZone;
use std::time::SystemTime;

/// Formats a file size into human-readable units.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats an optional modification timestamp in local time.
///
/// Returns `"-"` when `time` is `None` or outside `jiff::Timestamp`'s representable range.
pub fn format_modified(time: Option<SystemTime>) -> String {
    format_modified_in_tz(time, &TimeZone::system())
}

/// Formats an optional modification timestamp in the specified time zone as `YYYY-MM-DD HH:MM`.
///
/// Returns `"-"` when `time` is `None` or outside `jiff::Timestamp`'s representable range.
pub fn format_modified_in_tz(time: Option<SystemTime>, tz: &TimeZone) -> String {
    time.and_then(|t| Timestamp::try_from(t).ok()).map_or_else(
        || "-".to_string(),
        |ts| {
            ts.to_zoned_datetime(tz.clone())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz::Offset;
    use std::time::Duration;

    #[test]
    fn format_size_formats_bytes_kb_mb_and_gb() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(1024 * 1024), "1.0 MB");
        assert_eq!(format_size(1024 * 1024 * 1024), "1.0 GB");
        assert_eq!(format_size(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn format_modified_in_tz_formats_utc_positive_and_negative_offsets() {
        let utc = TimeZone::UTC;
        let jst = TimeZone::fixed(Offset::constant(9));
        let est = TimeZone::fixed(Offset::constant(-5));

        assert_eq!(format_modified(None), "-");
        assert_eq!(format_modified_in_tz(None, &utc), "-");

        let epoch = SystemTime::UNIX_EPOCH;
        assert_eq!(format_modified_in_tz(Some(epoch), &utc), "1970-01-01 00:00");
        assert_eq!(format_modified_in_tz(Some(epoch), &jst), "1970-01-01 09:00");
        assert_eq!(format_modified_in_tz(Some(epoch), &est), "1969-12-31 19:00");

        // 2026-12-12T07:30:45Z (seconds are truncated in YYYY-MM-DD HH:MM output)
        let known_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_060_645);
        assert_eq!(
            format_modified_in_tz(Some(known_time), &utc),
            "2026-12-12 07:30"
        );
        assert_eq!(
            format_modified_in_tz(Some(known_time), &jst),
            "2026-12-12 16:30"
        );
        assert_eq!(
            format_modified_in_tz(Some(known_time), &est),
            "2026-12-12 02:30"
        );
    }

    #[test]
    fn format_modified_returns_dash_for_out_of_range_system_time() {
        let out_of_range = SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_mins(5_000_000_000))
            .expect("year ~11476 should fit in platform SystemTime");
        assert_eq!(
            format_modified_in_tz(Some(out_of_range), &TimeZone::UTC),
            "-"
        );
    }
}
