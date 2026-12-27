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
        format!("{} B", bytes)
    }
}

/// Formats an optional modification timestamp in local time.
///
/// Returns `"-"` when `time` is `None` or outside `jiff::Timestamp`'s representable range.
pub fn format_modified(time: Option<SystemTime>) -> String {
    time.and_then(|t| Timestamp::try_from(t).ok())
        .map(|ts| {
            ts.to_zoned_datetime(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "-".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn format_modified_handles_none_and_timestamps() {
        assert_eq!(format_modified(None), "-");

        let epoch = SystemTime::UNIX_EPOCH;
        let expected_epoch = Timestamp::UNIX_EPOCH
            .to_zoned_datetime(TimeZone::system())
            .strftime("%Y-%m-%d %H:%M")
            .to_string();
        assert_eq!(format_modified(Some(epoch)), expected_epoch);

        // 2026-12-12T07:30:00Z
        let known_secs = 1_797_060_600_u64;
        let known_time = SystemTime::UNIX_EPOCH + Duration::from_secs(known_secs);
        let expected_known = Timestamp::from_second(known_secs as i64)
            .expect("known timestamp should be in range")
            .to_zoned_datetime(TimeZone::system())
            .strftime("%Y-%m-%d %H:%M")
            .to_string();
        let formatted = format_modified(Some(known_time));
        assert_eq!(formatted, expected_known);
        assert_eq!(formatted.len(), 16);
        assert_eq!(&formatted[4..5], "-");
        assert_eq!(&formatted[7..8], "-");
        assert_eq!(&formatted[10..11], " ");
        assert_eq!(&formatted[13..14], ":");
    }

    #[test]
    fn format_modified_returns_dash_for_out_of_range_system_time() {
        let out_of_range = SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(300_000_000_000))
            .expect("year ~11476 should fit in platform SystemTime");
        assert_eq!(format_modified(Some(out_of_range)), "-");
    }
}
