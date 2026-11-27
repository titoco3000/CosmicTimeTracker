// SPDX-License-Identifier: MIT

use jiff::{Zoned, civil::Weekday};
use rusqlite::Connection;

use super::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
    Month,
    Year,
    AllTime,
}

impl Period {
    /// Every variant, in the order the task-manager UI presents them.
    pub const ALL: [Period; 5] = [
        Period::Day,
        Period::Week,
        Period::Month,
        Period::Year,
        Period::AllTime,
    ];

    /// Parses a `tasks.main_metric` column value. The column isn't a SQL
    /// `CHECK`-constrained enum, so an unrecognized value falls back to
    /// `Day` rather than erroring — better a wrong-looking total than a
    /// crashed popup.
    pub fn from_metric_str(s: &str) -> Period {
        match s {
            "week" => Period::Week,
            "month" => Period::Month,
            "year" => Period::Year,
            "all_time" => Period::AllTime,
            _ => Period::Day,
        }
    }

    /// The canonical `tasks.main_metric` column value — the inverse of
    /// `from_metric_str`.
    pub fn to_metric_str(self) -> &'static str {
        match self {
            Period::Day => "day",
            Period::Week => "week",
            Period::Month => "month",
            Period::Year => "year",
            Period::AllTime => "all_time",
        }
    }

    /// Human-readable label for the "N this <period>" row text.
    pub fn label(self) -> &'static str {
        match self {
            Period::Day => "today",
            Period::Week => "this week",
            Period::Month => "this month",
            Period::Year => "this year",
            Period::AllTime => "all time",
        }
    }

    /// Short label for the period-picker buttons and manager-row totals
    /// line — kept to one word so five of them fit the popup without
    /// wrapping mid-word.
    pub fn short_label(self) -> &'static str {
        match self {
            Period::Day => "Day",
            Period::Week => "Week",
            Period::Month => "Month",
            Period::Year => "Year",
            Period::AllTime => "All",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeekStart {
    Monday,
    Sunday,
}

impl WeekStart {
    /// Parses a `settings.value` column value. Unrecognized/missing
    /// values fall back to `Monday`, matching `Period::from_metric_str`'s
    /// "wrong-looking default over a crashed popup" precedent.
    pub fn from_setting_str(s: &str) -> WeekStart {
        match s {
            "sunday" => WeekStart::Sunday,
            _ => WeekStart::Monday,
        }
    }

    /// The canonical `settings.value` column value — the inverse of
    /// `from_setting_str`.
    pub fn to_setting_str(self) -> &'static str {
        match self {
            WeekStart::Monday => "monday",
            WeekStart::Sunday => "sunday",
        }
    }

    /// Human-readable label for the settings-view picker.
    pub fn label(self) -> &'static str {
        match self {
            WeekStart::Monday => "Monday",
            WeekStart::Sunday => "Sunday",
        }
    }
}

/// Days to go back from `cur` to reach the most recent `target` weekday
/// (0 if `cur == target`).
fn days_since(cur: Weekday, target: Weekday) -> i64 {
    let cur = i64::from(cur.to_monday_one_offset()) - 1; // 0=Mon..6=Sun
    let target = i64::from(target.to_monday_one_offset()) - 1;
    (cur - target).rem_euclid(7)
}

/// `[start, end)` unix-second bounds for `period`, anchored on `now`'s
/// local date and timezone. `None` for `Period::AllTime` — there is no
/// boundary, sum every session.
pub fn period_bounds(period: Period, week_start: WeekStart, now: &Zoned) -> Option<(i64, i64)> {
    let tz = now.time_zone().clone();
    let today = now.date();

    let (start_date, span) = match period {
        Period::Day => (today, jiff::Span::new().days(1)),
        Period::Week => {
            let target = match week_start {
                WeekStart::Monday => Weekday::Monday,
                WeekStart::Sunday => Weekday::Sunday,
            };
            let back = days_since(today.weekday(), target);
            let start = today
                .checked_sub(jiff::Span::new().days(back))
                .expect("subtracting at most 6 days from a valid calendar date cannot overflow");
            (start, jiff::Span::new().days(7))
        }
        Period::Month => {
            let start = today.first_of_month();
            (start, jiff::Span::new().months(1))
        }
        Period::Year => {
            let start = today.first_of_year();
            (start, jiff::Span::new().years(1))
        }
        Period::AllTime => return None,
    };

    let start = start_date
        .at(0, 0, 0, 0)
        .to_zoned(tz)
        .expect("midnight on a valid calendar date is a valid zoned time");
    let end = start
        .checked_add(span)
        .expect("adding one day/week/month/year to a period start cannot overflow");
    Some((start.timestamp().as_second(), end.timestamp().as_second()))
}

/// Total tracked seconds for `task_id` within `period`, clipping any
/// session (including a still-open one, clipped to "now") to the period
/// window.
pub fn total_for_task(
    conn: &Connection,
    task_id: i64,
    period: Period,
    week_start: WeekStart,
) -> Result<i64> {
    total_for_task_at(conn, task_id, period, week_start, &Zoned::now())
}

/// Like `total_for_task`, but with `now` supplied explicitly (used by
/// tests to pin the period boundary and "still tracking" clip point
/// instead of depending on the wall clock).
fn total_for_task_at(
    conn: &Connection,
    task_id: i64,
    period: Period,
    week_start: WeekStart,
    now: &Zoned,
) -> Result<i64> {
    let now_secs = now.timestamp().as_second();

    let total = match period_bounds(period, week_start, now) {
        Some((pstart, pend)) => conn.query_row(
            "SELECT COALESCE(SUM(
                 MIN(COALESCE(end, :now), :pend) - MAX(start, :pstart)
             ), 0)
             FROM sessions
             WHERE task_id = :task_id
               AND start < :pend
               AND COALESCE(end, :now) > :pstart",
            rusqlite::named_params! {
                ":pstart": pstart,
                ":pend": pend,
                ":task_id": task_id,
                ":now": now_secs,
            },
            |row| row.get(0),
        )?,
        None => conn.query_row(
            "SELECT COALESCE(SUM(COALESCE(end, :now) - start), 0)
             FROM sessions
             WHERE task_id = :task_id",
            rusqlite::named_params! {
                ":now": now_secs,
                ":task_id": task_id,
            },
            |row| row.get(0),
        )?,
    };
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{add_manual_session, create_task, open_in_memory};
    use jiff::civil::date;

    fn at(y: i16, m: i8, d: i8, h: i8, min: i8, tz: &jiff::tz::TimeZone) -> i64 {
        date(y, m, d)
            .at(h, min, 0, 0)
            .to_zoned(tz.clone())
            .unwrap()
            .timestamp()
            .as_second()
    }

    #[test]
    fn day_bounds_clip_session_spanning_midnight() {
        let mut conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();
        let tz = jiff::tz::TimeZone::system();

        // Session runs from 23:00 yesterday to 01:00 today (2 hours total),
        // relative to "now" pinned at noon today.
        let now = date(2026, 8, 5)
            .at(12, 0, 0, 0)
            .to_zoned(tz.clone())
            .unwrap();
        let session_start = at(2026, 8, 4, 23, 0, &tz);
        let session_end = at(2026, 8, 5, 1, 0, &tz);
        add_manual_session(&mut conn, task_id, session_start, Some(session_end), None).unwrap();

        let (pstart, pend) = period_bounds(Period::Day, WeekStart::Monday, &now).unwrap();
        assert_eq!(pstart, at(2026, 8, 5, 0, 0, &tz));
        assert_eq!(pend, at(2026, 8, 6, 0, 0, &tz));

        // Only the 1 hour on the 5th (00:00-01:00) should count toward
        // "today"'s total; `now` is pinned above so this doesn't depend on
        // the wall clock.
        let total =
            total_for_task_at(&conn, task_id, Period::Day, WeekStart::Monday, &now).unwrap();
        assert_eq!(total, 3600);
    }

    #[test]
    fn week_bounds_monday_vs_sunday() {
        let tz = jiff::tz::TimeZone::system();
        // 2026-08-05 is a Wednesday.
        let now = date(2026, 8, 5)
            .at(12, 0, 0, 0)
            .to_zoned(tz.clone())
            .unwrap();

        let (mon_start, mon_end) = period_bounds(Period::Week, WeekStart::Monday, &now).unwrap();
        assert_eq!(mon_start, at(2026, 8, 3, 0, 0, &tz)); // Monday
        assert_eq!(mon_end, at(2026, 8, 10, 0, 0, &tz));

        let (sun_start, sun_end) = period_bounds(Period::Week, WeekStart::Sunday, &now).unwrap();
        assert_eq!(sun_start, at(2026, 8, 2, 0, 0, &tz)); // Sunday
        assert_eq!(sun_end, at(2026, 8, 9, 0, 0, &tz));
    }

    #[test]
    fn month_and_year_bounds() {
        let tz = jiff::tz::TimeZone::system();
        let now = date(2026, 8, 5)
            .at(12, 0, 0, 0)
            .to_zoned(tz.clone())
            .unwrap();

        let (mstart, mend) = period_bounds(Period::Month, WeekStart::Monday, &now).unwrap();
        assert_eq!(mstart, at(2026, 8, 1, 0, 0, &tz));
        assert_eq!(mend, at(2026, 9, 1, 0, 0, &tz));

        let (ystart, yend) = period_bounds(Period::Year, WeekStart::Monday, &now).unwrap();
        assert_eq!(ystart, at(2026, 1, 1, 0, 0, &tz));
        assert_eq!(yend, at(2027, 1, 1, 0, 0, &tz));
    }

    #[test]
    fn all_time_has_no_bounds_and_sums_everything() {
        let tz = jiff::tz::TimeZone::system();
        let now = date(2026, 8, 5)
            .at(12, 0, 0, 0)
            .to_zoned(tz.clone())
            .unwrap();
        assert_eq!(
            period_bounds(Period::AllTime, WeekStart::Monday, &now),
            None
        );

        let mut conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "all_time").unwrap();
        add_manual_session(&mut conn, task_id, 0, Some(3600), None).unwrap();
        add_manual_session(&mut conn, task_id, 10_000, Some(13_600), None).unwrap();
        let total = total_for_task(&conn, task_id, Period::AllTime, WeekStart::Monday).unwrap();
        assert_eq!(total, 7200);
    }

    #[test]
    fn period_from_metric_str_round_trips_known_values() {
        assert_eq!(Period::from_metric_str("day"), Period::Day);
        assert_eq!(Period::from_metric_str("week"), Period::Week);
        assert_eq!(Period::from_metric_str("month"), Period::Month);
        assert_eq!(Period::from_metric_str("year"), Period::Year);
        assert_eq!(Period::from_metric_str("all_time"), Period::AllTime);
        // Unrecognized values fall back to Day rather than panicking.
        assert_eq!(Period::from_metric_str("bogus"), Period::Day);
    }

    #[test]
    fn to_metric_str_round_trips_through_from_metric_str() {
        for period in Period::ALL {
            assert_eq!(Period::from_metric_str(period.to_metric_str()), period);
        }
    }

    #[test]
    fn week_start_round_trips_through_setting_str() {
        for week_start in [WeekStart::Monday, WeekStart::Sunday] {
            assert_eq!(
                WeekStart::from_setting_str(week_start.to_setting_str()),
                week_start
            );
        }
        // Unrecognized/missing values fall back to Monday.
        assert_eq!(WeekStart::from_setting_str("bogus"), WeekStart::Monday);
    }

    #[test]
    fn open_session_clips_to_now() {
        let tz = jiff::tz::TimeZone::system();
        let now = date(2026, 8, 5).at(12, 0, 0, 0).to_zoned(tz).unwrap();
        let now_secs = now.timestamp().as_second();

        let mut conn = open_in_memory().unwrap();
        let task_id = create_task(&conn, "Task", "day").unwrap();
        // Started 10 seconds before the pinned "now", still open.
        add_manual_session(&mut conn, task_id, now_secs - 10, None, None).unwrap();
        let total =
            total_for_task_at(&conn, task_id, Period::AllTime, WeekStart::Monday, &now).unwrap();
        assert_eq!(total, 10);
    }
}
