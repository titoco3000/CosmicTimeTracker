/// `HH:MM:SS`, for the big live timer.
pub fn format_hms(total_secs: i64) -> String {
    let total_secs = total_secs.max(0);
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

/// A short human-readable duration ("2h 15m", "9m", "45s"), for the
/// period-total line.
pub fn format_human(total_secs: i64) -> String {
    let total_secs = total_secs.max(0);
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m")
    } else {
        format!("{total_secs}s")
    }
}

const SESSION_DATETIME_FORMAT: &str = "%Y-%m-%d %H:%M";


/// `s.trim()`, or `None` if that's empty — for optional text fields
/// (session notes) where blank means "not set" rather than "set to the
/// empty string".
pub fn non_blank(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Formats a unix-seconds timestamp as `YYYY-MM-DD HH:MM` in the system's
/// local timezone, for pre-filling session start/end text inputs.
pub fn format_local_datetime(ts: i64) -> String {
    match jiff::Timestamp::from_second(ts) {
        Ok(t) => t
            .to_zoned(jiff::tz::TimeZone::system())
            .strftime(SESSION_DATETIME_FORMAT)
            .to_string(),
        Err(_) => String::from("(invalid)"),
    }
}

/// Parses a `YYYY-MM-DD HH:MM` string (interpreted in the system's local
/// timezone) into unix seconds. `None` on a blank or unparseable input —
/// callers that want to treat blank as "no bound"/"still tracking" should
/// check for that before calling this.
pub fn parse_local_datetime(s: &str) -> Option<i64> {
    let dt = jiff::civil::DateTime::strptime(SESSION_DATETIME_FORMAT, s.trim()).ok()?;
    let zoned = dt.to_zoned(jiff::tz::TimeZone::system()).ok()?;
    Some(zoned.timestamp().as_second())
}