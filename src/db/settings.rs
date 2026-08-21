// SPDX-License-Identifier: MIT

use rusqlite::{Connection, OptionalExtension, params};

use super::{Result, WeekStart};

const KEY_WEEK_START: &str = "week_start";

/// Reads the `week_start` setting, defaulting to `WeekStart::Monday` if
/// it's never been set.
pub fn get_week_start(conn: &Connection) -> Result<WeekStart> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![KEY_WEEK_START],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value
        .as_deref()
        .map(WeekStart::from_setting_str)
        .unwrap_or(WeekStart::Monday))
}

/// Persists the `week_start` setting, overwriting any previous value.
pub fn set_week_start(conn: &Connection, week_start: WeekStart) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY_WEEK_START, week_start.to_setting_str()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn week_start_defaults_to_monday_when_unset() {
        let conn = open_in_memory().unwrap();
        assert_eq!(get_week_start(&conn).unwrap(), WeekStart::Monday);
    }

    #[test]
    fn week_start_round_trips_through_get_set() {
        let conn = open_in_memory().unwrap();
        set_week_start(&conn, WeekStart::Sunday).unwrap();
        assert_eq!(get_week_start(&conn).unwrap(), WeekStart::Sunday);

        // Overwrites cleanly rather than erroring on the PRIMARY KEY.
        set_week_start(&conn, WeekStart::Monday).unwrap();
        assert_eq!(get_week_start(&conn).unwrap(), WeekStart::Monday);
    }
}
